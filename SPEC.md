# CROL: Composable Rust Object Language — Specification

Status: draft 1 (2026-11-03). Appendix A records the design decisions
made while writing it.

CROL is a text format for configuration and data files that load into
Rust data models through serde. It looks like RON, but a document holds
_operations_ as well as values: it can declare, replace, patch and remove
definitions, including ones written in other files and in lower-priority
_layers_. Many files, from many sources, combine into one data set
with fixed, predictable rules.

The key words _must_, _must not_, _should_ and _may_ are used in their
RFC 2119 sense.

---

## 0. Goals and non-goals

**Goals**

1. Data split over many files and layers (base data, extensions,
   local overrides) combines into one data set without code.
2. Every change says what it means: declare, replace, patch, remove,
   or default, and each is checked.
3. It maps onto ordinary `serde` types. No schema language; loading
   needs no derive of its own, except for `&default` and what serde
   cannot say (tools use an optional schema derive, section 10.9).
4. Evaluation is deterministic across platforms, so two machines that
   load the same sources get bit-identical data and fingerprints.
5. It works well in editors: a lossless syntax tree, precise spans,
   and for every value the list of operations that produced it.

**Non-goals**

- A programming language. CROL has no functions of your own, no
  conditional expressions, loops, imports or I/O. Every expression is
  pure arithmetic, boolean negation and structural combination, with
  built-in macros for numbers and comparisons (section 6.7). What depends on
  a condition is an entry, under a variant or a resolvable's parameters
  (sections 8, 6.8), never a value computed from data.
- A schema language. The format has no types. Types, defaults,
  required fields and the meaning of ids come from the Rust program
  (section 10), and for tools from a schema generated from it (10.9).
- Validation. Ranges, cross-field rules and the like are checked on the
  Rust side, by wrapper types or derive attributes. Data that needs
  logic to be valid is better written as code.
- Writing back edited source while keeping layout (only the formatter
  rewrites files).

---

## 1. Overview by example

Three layers, loaded in this order: `base`, `extension`, `local`.
`<dev>` and `<prod>` are _variants_ the application declared.

`base/services.crod`:

```rust
// A template: a named value, not a root key (section 6.1.2).
service_defaults := {
    replicas: 1,
    port: 8080,
    tags: ["managed"],
    env: { LOG_LEVEL: "info" },
    limits: Limits { cpu: 1.0, memory_mb: 512 },
},

+web: Service {
    ..&service_defaults,              // copy the template's fields in
    image: "web:1.4",
    depends_on: [@database],          // an id: names another key
    url: "http://web:" + &self.port,  // read late: the final web.port
},

+database: Service {
    ..&service_defaults,
    image: "postgres:17",
    port: 5432,
    depends_on: [],
    ..,                               // url and anything else: defaults
},

<prod> {
    web.replicas: 4,
    database.limits.memory_mb: & * 4,
},
```

`extension/cache.crod`:

```rust
+cache: Service {
    ..&service_defaults,
    image: "valkey:8",
    port: 6379,
    depends_on: [],
    ..,                               // fields left out take their defaults
},

web: & ~ {
    depends_on: & + [@cache],
    env.CACHE_URL: "redis://cache:" + &root.cache.port,
},

web.limits.memory_mb: 1024,
```

`local/overrides.crod`:

```rust
web.env.LOG_LEVEL: "debug",
web<dev>.replicas: 1,
-web<dev>.limits,                     // web takes the default `Limits` in dev
```

Result, as `crol eval --context prod web` prints it:

```rust
web: Service {
    replicas: 4,
    port: 8080,
    tags: ["managed"],
    env: {
        LOG_LEVEL: "debug",
        CACHE_URL: "redis://cache:6379",
    },
    limits: Limits { cpu: 1.0, memory_mb: 1024 },
    image: "web:1.4",
    depends_on: [@database, @cache],
    url: "http://web:8080",
},
```

Note how `url` reads the final `port`, because late references read the
_final_ value (section 7.3), and how `extension` patches `web` after
`base` wrote it. `database<prod>` has `memory_mb: 2048`: its `& * 4`
runs after the base chain is complete.

---

## 2. Lexical structure

### 2.1 Source text

- Source is UTF-8. A leading byte order mark is ignored. A file that is
  not valid UTF-8 is an error.
- A file's name ends in `.crol` or `.crod`, which state its mode
  (section 4).
- Line ends are `\n` or `\r\n`. Columns in diagnostics count Unicode
  scalar values from 1; tools that need UTF-16 columns convert.
- Whitespace is space, tab, `\r` and `\n`. Whitespace separates tokens
  and is otherwise meaningless, except where section 2.5 says a token
  must follow another directly, and where a line break separates two
  entries (section 5.3).

### 2.2 Comments

`// ...` to the end of the line, and `/* ... */`, which nest, as in Rust.
Comments are kept in the syntax tree (section 12.1), and evaluation does not see
them: they are in no value or fingerprint.

A **doc comment** is one or more `///` lines directly above an entry, each on a line
of its own: a blank line or another comment ends it. It documents that entry, for
tools (section 12.5). `//!` lines before anything but comments document the file.
`////` is an ordinary comment.

### 2.3 Identifiers and keywords

```
identifier ::= [A-Za-z_][A-Za-z0-9_]*
```

A lone `_` is not an identifier. Identifiers are case-sensitive.

- `true` and `false` are reserved everywhere.
- `use`, `as`, `schema`, `type`, `extends` and `super` are keywords
  only inside a document attribute (sections 4.1, 4.2).
- `self`, `parent`, `super`, `top`, `root` and `default` are keywords
  only directly after `&` (`&self`, `&parent`, `&super`, `&top`, `&root`,
  `&default`). Nothing is a keyword after `$` (section 6.1.4): `$root` is a
  constant named `root`. Everywhere else they are ordinary identifiers, so a field
  may be called `parent`, `top` or `root`. A self-relative reference to
  such a field is written `&self.parent`. (`super` is also a keyword in a
  document attribute, as above.)

Raw identifiers (`r#type`) are not supported. Rust keywords other than
the above are ordinary CROL identifiers (`type: "x"` is a field named
`type`; serde sees `type`).

### 2.4 Literals

| Kind    | Syntax                                                                                                                                                                                                  |
| ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| integer | `12`, `0x1F`, `0o17`, `0b1010`, `1_000`. No suffixes (`1u8` is an error).                                                                                                                               |
| float   | `1.5`, `1e3`, `2.5E-3`, `1_000.0`. A digit is required on both sides of `.` (`1.` and `.5` are errors). No `inf` or `NaN`.                                                                              |
| string  | `"text"` with Rust escapes (`\n \r \t \\ \0 \" \' \x7F \u{1F600}`, and `\` + newline to skip leading whitespace on the next line); raw `r"..."`, `r#"..."#`, any number of `#`. Strings may span lines. |
| char    | `'a'`, `'\n'`, `'\u{E9}'`, as in Rust.                                                                                                                                                                  |
| boolean | `true`, `false`                                                                                                                                                                                         |

A `-` before a number is the unary operator; section 6.2 says when the
result counts as a literal.

### 2.5 Punctuation and adjacency

```
{ } [ ] ( ) < > , : ; :: := . .. + - * / % ~ ~^ | & ^ @ ? ?? = # ! $
```

Four adjacency rules, all to keep one-token lookahead:

- In a reference, a name or keyword must follow `&` directly:
  `&port`, `&root`, `.&parent`. `& port` is an error ("a reference name must follow
  `&` directly"); `& + 1` is `&` plus 1.
- In an id, the identifier or string must follow `@` directly.
- In a constant, the name must follow `$` directly: `$port`. `$ port` is
  an error ("a constant's name must follow `$` directly").
- In a target, a `?` between steps has no space on either side (section 5.1):
  apart from them, it is the `?` of an entry.

`..` is one token; `...` is an error.

---

## 3. Values

The evaluated data consists of these values:

| Value       | Written as                            | Notes                                                                                    |
| ----------- | ------------------------------------- | ---------------------------------------------------------------------------------------- |
| boolean     | `true`                                |                                                                                          |
| integer     | `12`, `-3`                            | 128-bit signed during evaluation; range-checked against the Rust type on deserialization |
| float       | `1.5`                                 | IEEE 754 binary64; always finite                                                         |
| char        | `'a'`                                 |                                                                                          |
| string      | `"a"`                                 |                                                                                          |
| id          | `@web`, `@"odd id"`, `@a.b`, `@::web` | a name of a key, stored as a value (section 3.2)                                         |
| list        | `[a, b]`                              |                                                                                          |
| tuple       | `(a, b)`, `(a,)`, `()`                | `()` is the unit value; `(a)` is `a`                                                     |
| unit name   | `None`, `Red`, `Marker`               | a unit enum variant or unit struct                                                       |
| named tuple | `Some(1)`, `Rgb(1, 2, 3)`             | a tuple or newtype variant, or a tuple or newtype struct                                 |
| keyed value | `{ ... }`, `Service { ... }`          | a struct, struct variant or map (section 3.1)                                            |

The format does not distinguish a struct from an enum's struct variant,
or a unit struct from a unit variant: both are a name with a payload.
Which one it is, the Rust type decides when it is deserialized.

### 3.1 Keyed values

A keyed value has:

- an optional **type name**;
- **entries** from keys to values, in insertion order. Order is preserved and
  deterministic (section 7.6). Setting an existing key keeps its
  position; removing a key and adding it again moves it to the end;
- a **defaults flag**, set by `..`: fields it does not hold take their
  defaults (section 10.3, which also says when a type needs no `..`);
- a set of **defaulted fields**: fields removed with `-field` or
  `-?field`, which take their defaults even without the flag;
- a **scope flag**, set by `#[scope]` (section 6.1.2): the value is a
  scope for the ids in it (section 3.2). Spreads and merges OR it in as
  they do the defaults flag, and a value that replaces one starts without
  it.

Structs and maps are the same thing in CROL: one notation, one kind of
value. Whether a keyed value becomes a struct or a map is the Rust
type's business (section 10).

**Keys** are strings, integers or ids.

| Key                            | In an entry                       | In a path                         |
| ------------------------------ | --------------------------------- | --------------------------------- |
| a string that is an identifier | `port: 80` or `"port": 80`        | `.port` or `["port"]`             |
| any other string               | `"cache url": 1`                  | `["cache url"]`                   |
| a non-negative integer         | `12: "a"`                         | `[12]`                            |
| a negative integer             | `[-3]: "a"` (section 5.1)         | `[-3]`                            |
| an id                          | `@web: 1`, `@a.b: 1`, `@::web: 1` | `.@web` or `[@web]` (section 5.1) |

`port`, `"port"`, `.port` and `["port"]` all name the same key. A string
key and an integer key are never equal: `"12"` and `12` are different
keys. The formatter writes string keys bare when they are identifiers,
and paths with `.name` when it can.

**Id keys.** A key can be an id, with every form an id value has (section
3.2): `@web`, `@"odd id"`, `@settings.filter`, `@::web`. It says that the
key names another entry of the data, as the ids in a list of tags do:

```rust
+is_biological: Tag {}
+toxin_grenade: Weapon {
    damage: { amount: 23.0, bonus: { @is_biological: 47.0 } },
}
```

- An id key is never equal to a string or integer key: `@web` and `web`
  are different keys, and a value may hold both.
- **Two id keys are the same key when they name the same entry.** `@x` and
  `@::x` are one key where `@x` names the root's `x`, and two keys in a
  scope that has an `x` of its own. Setting, declaring, removing and
  merging all go by what a key names, at the place the keyed value ends up
  (section 3.2): a later layer's `bonus.@::is_biological: 50.0` sets the
  entry written above. A value holds each entry once, under the id first
  written for it, and that is the key it deserializes to, is printed with
  and is fingerprinted by (appendix B).
- **An id key has to name an entry.** One that names nothing is an error,
  where an id value that names nothing is a warning (section 10.5), since
  keys cannot be compared without what they name. A map whose keys may
  name things outside the data has string keys.
- **A value takes id keys or it does not.** A map keyed by `crol::Id`
  takes only id keys, and any other map, and every struct, refuses them
  (section 10.5). Root keys are no ids: they are what ids name.

Map keys of other Rust types are written as strings or integers: a unit
enum variant by its name (`Red: 1` for a `HashMap<Color, _>`). Boolean,
char, tuple and other keys are not supported.

### 3.2 Ids

An id `@x` is a name of a key, as a value. It is not a lookup: it
deserializes to the name, never to the value it names (section 10.5).
`@"any text"` writes ids that are not identifiers. An id may have
several keys, `@settings.filter`, or start from the root, `@::web`
(section 5.1).

**Scopes.** What an id names depends on the **scopes** around it: the
root, and every keyed value that is a scope, either by its scope flag
(`#[scope]`, section 6.1.2) or because the schema marks its type as one
(`#[crol(scope)]`, section 10.9). Without scopes, every id names a root
key, as an id written `@::x` always does.

**Resolution.** An id is resolved against the evaluated data of a
context, at the place its value ends up, not where it was written: a
template or spread copies an id into another block, and it resolves
there. An id key's place is that of the keyed value it is a key of.

1. Take the scopes around the id's place, innermost first, ending at
   the root. The value at the id's place itself is not one of them; the
   id keys of a value document's own root name its other keys.
2. `@x` names `x` in the first of these scopes that has the key `x`.
   `@::x` names the root key `x`.
3. In `@a.b`, `a` is found so, and `b` is a key of what `a` holds; every
   further key goes down the same way.
4. If a step finds nothing, the id is **unresolved**: it names nothing.

An inner key **shadows** an outer one of the same name: in a scope that
has a `filter`, `@filter` names that one, and `@::filter` the root's.

```rust
dashboard: Screen {
    layout: Stack { children: [@filter, @list] },   // dashboard.filter, .list
    +filter: TextInput { placeholder: "Filter" },
    +list: List {},
}
settings: Screen {
    layout: Stack { children: [@filter] },          // settings.filter
    +filter: TextInput { placeholder: "Search" },
}
```

with `Screen` marked `#[crol(scope)]`. Nothing evaluates through an id,
so resolution has none of the order dependence that section 6.1 rules
out for references: "there is no implicit lookup" is about `&`, which
reads values while they are evaluated. Ids in values are resolved after
evaluation, and change no value. Every id is reported with what it
resolved to (section 10.5).

**Ids in keys are resolved during evaluation**, since they decide which
entries a value has (section 3.1): they are part of its shape (section
7.5).

- Resolving a key needs the keys of the scopes around its value, not
  their contents, nor the value itself. As a late reference does (section
  7.3), it sees the final data: a key can name a key declared later, or in
  a later layer.
- Keys resolve where their value ends up. A template's keys are as
  written until it is spread; a spread or `~` resolves the keys it copies
  at the place it copies them to, and sets the entries they name there. A
  value that is at another place than where it was put together, as one a
  reference reads whole, has its keys resolved again there, and two of
  them that name one entry there are an error.
- A scope whose shape needs the value's own keys, such as one around it
  that spreads it, is a cycle (section 7.5). A scope that a later
  operation is still being applied to is no cycle where that operation
  starts from the scope's earlier value: a path entry, or a block or
  `& ~ { ... }` that merges with the value below. Its keys are then those
  of the earlier value with what the operation's own entries set and
  remove. When the data is whole, every key is checked against it: one
  that then names another entry than it did while its value was put
  together is an error, which says to write the key from the root or as a
  path id.
- The scopes are those of the data, `#[scope]`, and with a schema those
  of its `#[crol(scope)]` types (section 10.5). A value document has only
  the first.

### 3.3 Equality

Values are equal when they are the same kind and structurally equal.
Integers and floats are never equal to each other. Floats compare as
IEEE numbers (`0.0 == -0.0`). Keyed values are equal when their type
names and entries (as sets of key and value) are equal; entry
order, the defaults and scope flags and defaulted fields are ignored.
Ids are equal when they are written alike: `@x` and `@::x` are not. So
are the id keys of two values that are compared: each value has its
entries under the ids first written for them (section 3.1). This
equality is what list `-` uses.

**Identity** is stricter: values are identical when they are equal and
also have the same entry order, defaults and scope flags and defaulted
fields, and floats the same bits. Identity decides whether a context's value
"differs from the base" (sections 7.6 and 10.7, appendix B), since a
different flag or order changes how a value deserializes or is
fingerprinted.

---

## 4. Documents

A document is a file or an in-memory text. It is read in one of two
modes, and looking at a file's name tells which. `.crol` is the plain
default; `.crod` is what a document opts in to for layers and what comes
with them:

| Extension | Mode       | A document is                                           | Read by                                                                 |
| --------- | ---------- | ------------------------------------------------------- | ----------------------------------------------------------------------- |
| `.crol`   | value mode | one value, on its own                                   | `crol::from_str`, project files (12.4), schema files (10.10), and tools |
| `.crod`   | data mode  | operations on the root shared by a composition's layers | the composer and tools, as a layer (section 7)                          |

The rules that decide a document's mode, in every crate and tool:

1. **A file's extension states its mode.** `.crol` is value mode, `.crod`
   is data mode. The comparison is exact, and looks at what follows the
   last `.` of the name's last component.
2. **A file whose extension is wrong for how it is loaded is an error,
   never a silent skip.** A `.crol` file given as a layer, or found in a
   layer's directory (section 7.1), is an error; only the project file
   may lie there (12.4). A `.crod` file read as a value document, such as
   a project or schema file, is an error.
3. **Text has no extension, so the API call states the mode.**
   `crol::from_str` and its variants always mean value mode, and the
   composer always means data mode: documents given to
   `CrolLayer::from_sources` are data mode, whatever their paths say.
4. **A name with any other extension, or none, states nothing**, and the
   API that loads it decides, as rule 3 does for text: a `SourceId` of a
   file loader (section 10.7) with such a name, or a file given by path
   (`crol check notes.txt`, `--project my-project`). In a directory, such a
   file is not a document and is left out.

The rules apply to a source's identity as they do to a file's name, so
`embedded:data/base.crol` from a file loader is refused as a layer.

**Data mode** (layered data, section 7). The document is a list of
entries operating on the _root_. The outer braces may be left out:

```rust
+a: 1,
+b: 2,
```

and

```rust
{
    +a: 1,
    +b: 2,
}
```

are the same document. A type name on the outer braces, a spread at the
root, or a document that is not entries is an error. A `..` at the root,
also in a root variant block, lets fields of a root struct take their
defaults (sections 7.4, 10.3).

**Value mode** (`crol::from_str`). The document is one expression: the
whole file is a single value, like a RON file. If the document parses
as entries, it is the keyed value they build (outer braces optional,
an optional type name allowed). `&root` refers to the document's own
value. There are no layers; `&` at the top level is missing.

The parser decides between entries and an expression by the first
tokens: a document is entries when it is empty or begins with `+`,
`?`, `..`, `<`, an identifier followed by `=` or `:=` (a bind), `-`
followed by an identifier, string or `[`, or a target followed by `:`.
Otherwise it is an expression. An expression document ends with its
expression: a line break separates entries, not expressions, so `1`
and `2` on two lines are an error, and line breaks inside the
expression mean nothing, as inside brackets (section 5.3).

### 4.1 Document attributes

A document may start with **attributes**, before its first entry or
expression (comments may come before them):

```rust
#![use(app::net::Config, app::db::Config as DbConfig)]

listener: Config { port: 8080 },
database: DbConfig { url: "postgres://db" },
```

There are five attributes, `use`, `schema`, `type`, `extends` and
`variant`; any other is an error, so that others can be added later.
Several `use`, `extends` and `variant` attributes, and several paths in
one `use`, are allowed; the others appear at most once. Attributes apply in both data and
value mode, to the whole document.

**`use(path)`** says which schema type a type name in this document
means, when the schema has several types of that name (section 10.9). A
path is a Rust module path followed by the type's name _as data writes it_
(its serde name): `app::net::Config`. For the loader, a `use` without
`as` changes nothing; tools use it to resolve the name, and report a
path that names no schema type.

A generic type is written with its arguments, as type expressions
(section 6.1.2): `#![use(app::Pair<u32, String>)]`. The schema file writes
the same instantiation as `"app::Pair<U32, String>"` (section 10.10).

**`use(path as Alias)`** also lets the document write `Alias` for that
type. The loader replaces `Alias` by the path's last segment wherever a
name is written (a block's type name, a named tuple, a unit name), so
`DbConfig { ... }` above is checked as `Config` by the deserializer.

**`schema(...)`** names the schema that tools check this document
against, as one of:

| Form                                       | Schema                                                                                                                            |
| ------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------- |
| `::crol::schema`                           | a file, by module path (section 4.2)                                                                                              |
| `"https://example.org/app/v2/schema.crol"` | a file fetched over HTTPS                                                                                                         |
| `"crate:app@2.1"`                          | the schema a crate publishes, for a version requirement as in `Cargo.toml` (`@` and the requirement may be left out: any version) |
| `"crate:app@2.1#theme"`                    | the schema the crate publishes under the name `theme`                                                                             |
| `"crate:app@2.1#crol/theme.crol"`          | the file at that path in the crate's package                                                                                      |

A string that starts with neither `https://` nor `crate:` is an error.

A crate publishes its schema by including the file in the package and
naming it in its `Cargo.toml`, and may publish more, by name:

```toml
[package.metadata.crol]
schema = "crol/schema.crol"   # the default when the table exists
schemas = { theme = "crol/theme.crol", ui = "crol/ui.crol" }
```

(These paths are Cargo's, relative to the package, like `include`; they
are not CROL module paths. A schema is a value document, so a path or URL
ending in `.crod` is an error.)

What follows `#` is a path if it ends in `.crol`, and a name otherwise: a
name of `schemas`, made of ASCII letters, digits, `-` and `_`. A name that
the table does not have is an error that lists those it has. A path needs
no metadata, and has to stay inside the package, as the paths of the
table do. A URL names one file already, so it takes no `#` of this kind.

Tools resolve `crate:app@2.1` in order: a package of that name and a
matching version in the current Cargo workspace or its dependencies (by
`cargo metadata`); the same in the local Cargo registry cache
(`~/.cargo/registry/src`); the package downloaded from crates.io, highest
matching version. A crate-based schema suits applications installed
with `cargo install` and libraries whose types appear in other
programs' configuration.

```rust
#![schema("https://example.org/app/v2/schema.crol")]

Config {
    listen: "0.0.0.0:8080",
}
```

- It is for tools only; the loader ignores it, since the application
  has the types.
- It is mainly for documents outside a project: a configuration file
  that users of an application edit, with nothing but the file.
- **The root type.** A schema's root type means, in value mode, the
  type of the whole document (unless the document has a top-level type
  name). In data mode what it means depends on the kind of type, below.
- For a document in a project, it overrides the project file's schema
  for that document. In a layer, every document should agree with the
  project's schema; tools warn about one that names another.
- A remote schema (a URL, or a crate downloaded from crates.io) is
  fetched over HTTPS only, cached, and used from the cache when
  offline. The language server's `remote_schemas` setting
  (default on) and `crol --offline` turn fetching off; cached copies
  and local crates are still used.
- **The cache** is `CROL_CACHE_DIR` if set, else `crol` in the platform's
  cache directory (`$XDG_CACHE_HOME` or `~/.cache`, `~/Library/Caches`,
  `%LOCALAPPDATA%`). A URL is fetched again once per process (each
  `crol` run, each language server session); when that fails, the
  cached copy is used. A crate's schema is downloaded once per version,
  since published versions do not change; only the version list is
  fetched again. Only the schema file is kept, never the package.
- Fetching needs a feature of `crol`: `remote-schemas` fetches with a
  blocking client (`schema::resolve_remote`), `remote-schemas-async`
  with Tokio and reqwest (`schema::resolve_remote_async`, and
  `resolve_remote` on a runtime of its own). `crol-cli` and `crol-lsp`
  enable the async one by default. The language server never waits for
  a fetch: it evaluates with the cache, says the schema is being
  fetched, and evaluates again when it arrives.
- At most one `schema` attribute per document.

**The root type in data mode.** The root of layered data is a keyed value
once it is composed. A type that deserializes from a keyed value describes
that whole value, as `compose::<T>()` reads it; any other type cannot, and
is the type of each root value:

| Root type                                              | In data mode       | A root key is                    |
| ------------------------------------------------------ | ------------------ | -------------------------------- |
| a struct                                               | the whole document | a field of it                    |
| a map (`IndexMap<String, V>`)                          | the whole document | a key of it, and its value a `V` |
| an enum, of any representation, with any variants      | each root value    | the name of a value of that type |
| a scalar, list, tuple, tuple struct, unit struct       | each root value    | the name of a value of that type |
| a newtype, a `#[serde(transparent)]` type, `Option<T>` | what it wraps says | as for what it wraps             |
| a path no type in the schema has                       | nothing is checked | a name                           |

- This goes for the type that applies, however it is chosen: the schema's
  root, `root` of the project file (section 12.4), or the `root` of
  `crol::check`. An alias is no type of its own: serde and the schema see
  what it stands for.
- Every consumer has this one rule, from `SchemaFile::data_root`: checks,
  `fill_defaults`, `&default` and the language server.
- `#![type(...)]`, `files` and a top-level type name are for value-mode
  documents, where nothing of this applies: the type there is always that of
  the whole document. `type` stays an error in data mode.
- **Completeness is of the composed root.** Only the final value is
  checked (section 10.2), and the final value of a whole document is the
  root of all layers. A layer on its own is no whole: it leaves out what
  other layers set, in `crol check` and in the editor. A `.crod` document on
  its own, with what it extends, is its own whole. Each evaluated context is
  checked (section 8.1), the base among them, so a field set only in a
  variant block is missing in the base, as in a block.
- **Where it is reported.** A root is written nowhere, so what is wrong
  with it as a whole, such as a missing field, is reported at the start of the
  top document: the last document of the last layer.
- A template (`t := ...`) is no root key, and so no field. An unknown root
  key is the unknown field of section 10.2, on the value of the key.

**`type(Name)`** gives the type name of a value-mode document written as
entries, which has no outer block to carry one:

```rust
#![type(Config)]

port := 8080,
listen: "0.0.0.0:" + &port,
admin: "127.0.0.1:" + (&port + 1),
```

It is the same as writing the entries inside `Config { ... }`: the name
is resolved like any type name (`use` applies), and the deserializer
checks it (section 10.2). It is an error in data mode, where the root
has no type, and in a document that is an expression or a named block.

**`extends(path)`** names the documents this one is written on top of:

```rust
#![extends(super::defaults::services)]

web.replicas: 4,
```

- The module path (section 4.2) names a `.crod` file or a directory.
  Each `extends` is a layer below this document, in the order written; an
  extended document's own `extends` come below it. A document that is
  already loaded is not loaded again: a directory named twice is loaded
  once, and a directory that holds documents loaded before it leaves them
  out. A layer the application or the command line names itself is not
  loaded for an `extends`, and stays whole. A cycle is an error.
- **Within a layer**, an `extends` whose module path, read from the
  document's directory without leaving the layer, names documents of the
  same layer orders them: they come first (section 7.1). This holds
  whatever the loader does with `extends`, and loads nothing; a path from
  the root directory (`::`) is always a layer below.
- **Tools** always follow it: they evaluate the document on top of those
  layers, so the editor shows the values below, the merged results, and
  the templates and keys the document can use. Diagnostics in extended
  documents are not reported, only in the document itself: an `extends`
  that cannot be followed (it names nothing, or forms a cycle) and the
  first error in what an `extends` brought in are shown on its module
  path. The other `extends` of the document are still followed.
- **The loader** follows it only with `CrolConfig::load_extends`
  (section 10.7); by default it ignores it, and the application decides
  what is loaded and in which order. Either way `extends` only adds
  layers below: it is not an import, and makes nothing visible that
  layering does not.
- It is an error in value mode, which has no layers.
- In a project, the project file's layers take precedence; tools warn
  when an `extends` names something that is neither a lower layer nor in
  the document's own layer.

**`variant(group: name)`** declares a variant of the data: it adds `name`
to the group `group`, which the application has opened (section 8.1):

```rust
#![variant(civ: empire)]

bomber<empire>.hp: & + 2,
```

Variants are declared before anything is evaluated, from every document
of every layer, so a document can use a variant that a layer above it
declares. It is an error in value mode, which has no variants.

Errors: two `use`s that give one name to different types; an alias that
is a reserved word; more than one `schema` or `type`; `type` in data
mode, on a document that has a type name, or on an expression; `extends`
or `variant` in value mode; a cycle of `extends`; an attribute after the
first entry or expression.

### 4.2 Module paths

Documents and code name files with **module paths**, as Rust names
modules, never with file system paths, so they read the same on every
platform.

| Path                        | Starts from                                                                                                                                                                         |
| --------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `::defaults::services`      | the **root directory**: `CrolConfig::root_path` (section 10.7); for tools, the project file's directory, else the working directory (CLI) or the workspace folder (language server) |
| `defaults::services`        | the directory of the document it is written in; in code, the root directory                                                                                                         |
| `super::defaults::services` | the parent of that directory; `super` may repeat (`super::super::x`), only at the start                                                                                             |

A document given by a bare file name (`x.crod`) is in the working
directory, as `./x.crod` is, here and for what is looked up from a
document's directory, such as a `crate:` schema (section 4.1).

Every segment but the last names a directory. A module path has no
extension: what it is resolved for says which one its last segment has.

- For a layer or an `extends`, data mode, the last segment names the file
  `services.crod` or the directory `services/` (every `.crod` file below
  it, as section 7.1 reads directories).
- For a `schema` attribute and `Project.schema`, value mode, it names the
  file `services.crol`. (`FileLoaders::resolve_value` does this for
  an application, section 10.7.)

`services.crod` and `services.crol` may both exist: they are found by
different things. Errors: the file and the directory both exist; nothing
exists; `super` above the root directory; a file of the other mode and
nothing that fits (rule 2 of section 4, not "names nothing"). A file or
directory whose name is not an identifier (`my-file.crod`) or is hidden cannot be
named by a module path; code can still load it by a file system path.

This describes the default file loader. A module path is resolved by the
file loaders (section 10.7), the same way in all of them: its form is
checked, `super` above the root is an error, and only then does any
loader see it, as the names from the root to what it names, and what it
is looked for as (`ModulePath::mode()`). Another loader
decides what those names are in its own tree, which need not be a
directory. A document it loaded still has a directory in that tree (its
path without the last name), from which its relative paths start.

---

## 5. Entries

An entry is an operation on a **target**: a key, followed by an
optional path into its value.

| Entry                | Name          | Meaning                                                                                                | Error when              |
| -------------------- | ------------- | ------------------------------------------------------------------------------------------------------ | ----------------------- |
| `+target: expr`      | declare       | give the target its first value                                                                        | it is set               |
| `target: expr`       | set           | replace the target, or create it                                                                       |                         |
| `?target: expr`      | ensure        | set the target if it is not set; otherwise nothing                                                     |                         |
| `^target: expr`      | replace       | as set, but the value never merges with what is there (section 5.2)                                    |                         |
| `-target`            | remove        | remove the target                                                                                      | it is not set           |
| `-?target`           | remove if set | remove the target if it is set; otherwise nothing                                                      |                         |
| `!` after the prefix | seal          | as without it, and seal the target: `!t: e`, `+!t: e`, `?!t: e`, `^!t: e`, `-!t`, `-?!t` (section 5.4) | the target is sealed    |
| `<c> { entries }`    | variant block | the entries apply under condition `c` (section 8.2)                                                    |                         |
| `..operand`          | spread        | copy the keyed value's entries in                                                                      | it is not a keyed value |
| `..`                 | defaults      | fields left out take their defaults (section 10.3)                                                     |                         |
| `name = entry`       | bind          | names the entry's target (section 6.1.1)                                                               |                         |
| `name := expr`       | value bind    | names a value; at the top level, a template (section 6.1.2)                                            | defined twice           |

A target is **set** when the data holds a value for it, even `None`.
This is about the data alone: a field of a struct is not set until an
entry sets it, though its type always has it. So these entries mean the
same for the keys of a map and the fields of a struct, with or without
a schema.

### 5.1 Targets and paths

A target is a key (section 3.1) followed by **selectors**:

- `.name` — the string key `name`;
- `.0`, `.1`, … — a tuple element, or an element of a named tuple's
  payload (`Rgb(1, 2, 3)`); `.0` is the first element. On a keyed
  value, `.0` is an error: write `[0]`;
- `[key]` — the accessor, with a string or integer inside: any key
  (`["cache url"]`, `[12]`, `[-3]`), or on a list, an index (a
  non-negative integer). Whether `[3]` is a key or an index depends on
  the value it is applied to. An identifier in brackets (`[port]`) is
  an error, since a bare identifier is never a lookup: write `.port`;
- `.@id` and `[@id]` — an id key (section 3.1): `bonus.@is_biological`,
  `bonus[@::is_biological]`;
- on a named tuple of one element (`Some(x)`, `Trooper({ ... })`), `.name`
  and `[key]` go into that element: `w.damage` with `w: Some({ damage: 5 })`
  is `5`, the same as `w.0.damage`. In a target, the result stays in the
  named tuple. On a named tuple of any other length they are an error;
- `<c>` — a variant condition (section 8.2). Several in one path combine
  with `&`.

A target may also start with an accessor, which then applies to the
keyed value the entry is in. This is needed only for negative integer
keys (`[-3]: "a"`, `-[-3]`), since `-3: "a"` would read as removing
key `3`.

**Root keys** are strings: `web: ...` or `"odd id": ...` at the root, and
`&root.web` or `&root["odd id"]` to reach them. An integer key at the root
is an error.

**Path ids.** An id takes the selectors `.name` and `["key"]`, directly
after it, as keys of its own (section 3.2): `@settings.filter`,
`@"odd id"["x y"]`, `@::settings.filter`. They name string keys only:
`[3]`, `.0` and `<c>` after an id are errors, since an id names a key, not a
list element that moves when the list changes. `@::` is written with no
space after `@`.

**Id keys in paths.** The same holds for an id that is a key: in
`@a.b: 1` and in `m.@a.b: 1` the key is the id `@a.b`. An id in brackets
is whole, so a path goes on after it: `[@a.b].c: 1` sets `c` in the entry
of `@a.b`, and `m[@a].b` reads `b` in the entry of `@a`. A condition or a
`?` ends an id's own keys too: `@a<prod>: 1`.

- In a target, the id is a key of the value the path has reached, and
  resolves at that value's place (section 3.2): `bonus.@::x: 50` sets the
  entry of `bonus` that names the root's `x`, whichever id it was written
  with.
- In a reference, `&bonus[@is_biological]`, the id resolves where it is
  written, as an id value there would, and the entry is then looked up by
  what it names. Where the value has no such entry it is missing (section
  6.5).

**Path entries.** For a target with selectors, every step but the last
must exist; a missing step is an error naming it. The operation then
applies at the last step:

- set, replace, declare and ensure work on keys. On list indices and
  tuple elements only set and replace work, and the index must exist.
  Whether a key is a known field of a struct, the deserializer decides
  later. A set to a block merges, as in section 5.2, unless the path is
  in the entries of a `~^`.
- remove works on keys, and on list indices (later elements move down).
  Removing a tuple element is an error.
- `-?target` is a remove that is no error where `-target` would find
  nothing: where the key, a step before it, or the list index is not
  set, it changes no value. A key it names is still added to the
  defaulted fields (section 5.2), as for `-target`.

A path entry is always a patch: `web.replicas: 4` needs `web` to exist.

**Optional steps.** A `?` after a step that is not the last makes the path go
through that step whatever it holds: `foo.bar?.baz: 2`. The key can have one too,
and so can any number of steps: `a?.b?.c: 1`.

- Where the step is not set, or is `None`, it starts from its default, found as
  below, with or without `init_defaults`. With no default, it starts from `{ .. }`.
  A required field left out of that fails when it is deserialized.
- Where it holds `Some(x)`, the path goes into `x`, and the result stays in the
  `Some`.
- Anything else, the path goes into as it would without the `?`, and a step that
  cannot go on is the same error.

`&` in such an entry reads what the step starts from. A `?` goes in a target, not a
reference, where `??` says what to do about a missing value (section 6.5). It
cannot make a list longer: `a.list[5]?.b` needs the index to exist. It must directly
follow a key, field or accessor and directly precede the next step, not a
condition, so that it is never the `?` of an entry on the next line. To set the last
step only if it is not set, write `?a.b`.

**Initialising defaults.** With the option `init_defaults` and a schema
that records defaults (section 6.1.3), a field that was left out does
not stop a path. In a data-mode document, where a step of a path would be
missing, or is an `Option` that is `None`, it holds its default instead,
so that `web.limits.cpu: 2.0` works when `limits` was left out:

- A field's default is found as `&default` finds it, from the nearest
  type name: of the value the path goes through, else of the blocks
  around the entry, else the root type.
- An `Option` with no default of its own, or `None` as its default,
  starts from the default of the type it holds, if that type has one.
- `&` in such an entry reads the default, and a block that merges
  (section 5.2) with a field left out starts from it.
- A step with no default is missing as before, and an error.

The default is part of the context the entry applies in: under a
condition it fills in the field in that context only. The option changes
nothing for data whose paths all exist.

### 5.2 Blocks

A block `Name? { entries }` builds a keyed value in three steps:

1. Start from the block's **start value**: the left operand when the
   block is the right side of `~` or `~^` (a _patch block_), the value
   below when the block merges (below), and an empty keyed value
   otherwise (a _whole-value block_).
2. Apply every spread, in source order, wherever it is written. A
   spread merges the source's entries into the block as `~` does
   (section 6.4), ORs its defaults and scope flags into the block's, and adds its
   defaulted fields to the block's. A spread's operand is a postfix expression (section 9):
   `..&root.x`, `..{ ... }`, or in parentheses, `..(&root.a ~ { b: 1 })`.
3. Apply the other entries in source order. `..` sets the defaults
   flag, wherever in the block it is written.

So explicit entries always win over spreads; `+field` fails if a spread
supplied `field`; `?field` keeps a value that a spread supplied.

`-key` removes the entry and adds the key to the defaulted fields, so a
struct field takes its default. `-?key` does the same, and is no error
where the key is not set: the key is added to the defaulted fields all
the same, so a field removed with `-?` takes its default whether or not
anything set it. Setting the key again (`+key`, `?key`,
`key`) takes it out of the defaulted fields.

Entries inside a block may have paths (`limits.cpu: 2.0`), which
navigate into what the block holds at that point.

**Merging is deep.** A block with a start value or a spread is a
_merging block_. In one, an entry `key: { ... }` whose value is written
as a block merges with what `key` holds: the nested block is a patch
block with that as its start value, and so on at any depth. So in a
patch, `limits: { cpu: 2.0 }` changes `cpu` and leaves the rest of
`limits`. The same goes for a path entry whose value is a block
(`web.limits: { cpu: 2.0 }`). A named tuple with a block among its elements
counts as written as a block: over a named tuple of the same name, each such
block is a patch of the element at its position, so `weapon: Active({ range: 5 })`
changes `range` and leaves the rest. Other elements replace theirs, and over
anything else the named tuple replaces.

It merges only when what the key holds is a keyed value and the type
names agree (equal, or one absent). Otherwise the block replaces it, so
a struct variant replaces another variant, and over nothing it is a
whole-value block. A value that is not written as a block
(`limits: &root.x`, `tags: ["a"]`) replaces what is there; lists never
merge.

To replace a value in a merging block, write `^limits: { cpu: 2.0 }`.
`~^` is a _shallow_ merge: the entries of its block set their keys, and
blocks in them do not merge. A whole-value block with no spread does not
merge:
`{ a: { x: 1 }, a: { y: 2 } }` is `{ a: { y: 2 } }`.

**Type names.** A block's type name is checked against the start value
when the block is a patch (section 6.4), and against the Rust type at
deserialization (section 10.2). A block without one takes the start
value's name.

### 5.3 Separators

Entries are separated by a comma, a line break, or both. A trailing
comma is allowed. Two entries on one line with no comma between them
are an error.

```rust
name: "web"
port: 80,
limits: { cpu: 1.0, memory_mb: 512 }
env: {
    LOG_LEVEL: "info"
    PORT: &root.port
}
```

This holds wherever entries are: at the top level, in any block (so a
document means the same with and without its outer braces, section 4)
and in a variant block. Elements of a list or tuple, and attribute
arguments, are separated by commas only, and a line break inside `(...)`
or `[...]` means nothing, except in a block there. An element has no
shape that tells it from the expression before it: in a list, `1` with
`-2` on the next line could be two elements or one, and it stays one,
the value `-1`.

Two tokens have a **line break** between them when a `\n` lies between
them, in whitespace or in a comment, so `\r\n` counts, a `// comment`
at the end of a line changes nothing, and a line break inside a string
does not count.

Expressions read as far as they can, across lines: a value may continue
on the next line, with the operator at the end of a line or the start
of the next. A line break ends the entry only when the next line
**begins an entry**. Only four tokens can both continue a value and
start an entry; what follows them, on that same line, decides:

| Line starts with | Begins an entry when                                                 | Otherwise it continues the value |
| ---------------- | -------------------------------------------------------------------- | -------------------------------- |
| `+`              | a target and `:` follow: `+b: 2`                                     | `+ 2`, `+ b`, `+ "text"`         |
| `-`              | an identifier or string follows: `-b`, `-"odd key"`                  | `- 2`, `- &x`, `- ["x"]`         |
| `[`              | it is an accessor, with any selectors, and `:` follows: `["a b"]: 1` | `[0]`, `["key"].name`            |
| `<`              | it is a variant and `{` follows: `<prod> {`                          | `<prod>`, `<prod>.name`          |

Any other line needs no such look: `?`, `^`, `..`, a key or a bind can
only start an entry, and so can `!` with a target and `:` after it
(`!b: 2`, section 5.4): a negation never continues a value, and `.`, `*`, `/`, `%`, `~`, `~^`, `|`, `??` can only
continue a value: `??` is one token, not two `?`. A `(` or `{` continues a bare name, as a named tuple or a block's
type name, and otherwise is an error. A value also goes on when what is
before the line break needs it: a line that ends with a binary operator,
`:` or `:=`. After a `:`, a line that begins an entry is an error for
the missing value, except that `-x` there is the value, negated.

```rust
a: 1
+b: 2                 // two entries
total: &root.base
    + &root.extra     // one entry: the line after is no entry
    - 2
text: "a"
    + "b"             // one entry
c: &root.x
    .name             // one entry: `.name` continues the path
d: &root.x
["odd key"]: 3        // two entries
e: Rgb
    (1, 2, 3)         // one entry, a named tuple
f: 1 +
    2                 // one entry
g: &
-h                    // two entries: `&`, then a remove
```

The same goes for a remove's target and the operand of a spread:
`-a` then `[0]: 1` on the next line are two entries, and so are `..`
then a line that begins an entry; `..` then `&x` is a spread of `&x`.

A line that does not begin an entry stays with the value, so a mistake
is an error rather than a different document: `a: 1`, then `+b`, then
`.c: 2` reads `1 + b.c`, and the `:` is an error. So is `a: 1 +` then
`b: 2`, and a line that starts with `@`, or with `(` after anything but
a name. An entry's start, up to its `:` or `{`, must be on one line for
a line break alone to separate it; with a comma before it, it may
spread over lines as before.

**A remove of an integer or accessor key needs its comma**, since
`-12` and `-[0]` on a line of their own always continue the value, as
subtraction: a number from a number, a list from a list. After `a: 5`,
`-12` on the next line is the value `-7`. Write `a: 5,` to remove key
`12`; after a remove or a variant block, where there is no value to
continue, a missing comma here is an error. `-?12`, `-?[0]` and `-!12`
need no comma: `-?` and `-!` never continue a value.

A file whose entries were all separated by commas means what it always
did, with one exception: `a: &x`, then `-b` or `-"b"` on the next line,
used to be a subtraction of a unit name or a string. That is an error
whenever it is evaluated, so only a value that was never read, or
whose left side was missing under a fallback, ever got past it; it is now
a remove.

### 5.4 Seals

`!` right after an entry's prefix **seals** its target: from then on, the
key keeps the value it has. `seal!(value)` (section 6.7) seals everything
in a value.

| Entry            | Meaning                                             |
| ---------------- | --------------------------------------------------- |
| `!target: expr`  | set the target, and seal it                         |
| `+!target: expr` | declare it, and seal it                             |
| `?!target: expr` | ensure it, and seal it, whether or not this sets it |
| `^!target: expr` | replace it, and seal it                             |
| `-!target`       | remove it, and seal it as unset                     |
| `-?!target`      | remove it if it is set, and seal it as unset        |

```rust
// base/units.crod
+archer: {
    !id: 4,                  // sealed
    !stats: { range: 6 },    // sealed: `stats` keeps this value
    hp: 30,
}

// mods/balance.crod
archer.hp: & + 5                      // fine
archer.stats.range: 8                 // fine: what `stats` holds can change
archer: & ~ { stats: { range: 9 } }   // fine: the merge keeps the value
archer.id: 7                          // error: `id` is sealed
archer.id: 4                          // error too, though it is the same value
archer.stats: 5                       // error: it would replace the value
archer.stats.extra: 1                 // error: the value keeps its keys
-archer.id                            // error
?archer.id: 9                         // warning: this never sets `id`
```

- **A sealed key keeps its value.** After the seal, an operation that
  sets the key again is an error, whatever it gives, the value it has
  too, and so are a declare, a replace (`^`) and a remove. A target
  sealed as unset cannot be set again. The operation is skipped, so what
  comes after it is checked against the value as it was. Reading is
  unaffected.
- **What the value holds can change.** A path goes into it as into any
  value, and an entry whose value merges with what the key holds (a
  block where blocks merge, section 5.2, a path entry's block, or
  `& ~ ...`) sets nothing: the value stays, and what is in it changes.
  Such a merge must merge: where it would replace instead, as over
  another type name or a value that is not keyed, or with `~^` over the
  key, it is an error. The value keeps its keys: no key can be added to
  it or removed, by a path, an entry or a merge, and a list keeps its
  length. What its keys hold changes freely, unless they are sealed too.
- **`seal!` seals everything.** `seal!(value)` takes a keyed value, and
  seals every key in it so that nothing at any depth below them can
  change; the value keeps its keys. The key it is set to is not sealed:
  `x: seal!({ ... })` can be replaced, `!x: seal!({ ... })` cannot.
- **What holds a seal is not sealed.** Replacing or removing a value that
  holds sealed keys changes no sealed value; it drops the value that
  holds them: `^archer: { ... }`, `-archer`, or a definition of `archer`
  in a higher layer (section 7.2). The new value has no seals but its
  own.
- **Merging carries seals; spreading does not.** A patch block, a
  merging block, `a ~ b` and `a ~^ b` keep the seals of what they start
  from, those of `seal!` among them, and add those of what they merge
  in. An entry of what is merged in that reaches a sealed key follows the
  rules above, as an entry over it would. `~^` is shallow: a value it
  replaces goes, with any seals inside it. A spread copies the values of
  the source's keys, not their seals, so `{ ..&base, id: 7 }` may set a
  key `base` seals, where `&base ~ { id: 7 }` may not. Seals inside the
  copied values stay.
- **Through layers.** A seal holds for the rest of the key's chain
  (section 7.2): later in its layer and in every layer above it.
- **Ensure.** `?target` on a sealed target is a warning, not an error,
  since it never sets it. It is reported only where it meets the seal in
  every context it is evaluated in: where some context lets it set the
  target, nothing is.
- **Variants.** A conditional seal (`<prod> { !debug: false }`) holds in
  the contexts where its condition does, for the operations after it in
  the chain of each (section 8.3). It holds in every context for what is
  written after it, later in its layer or in a higher one: an operation
  there that sets the target again or removes it is an error even where
  the condition does not hold, and this is found before evaluating.
  Changes inside the target are checked in the contexts where the seal
  holds. So an operation on the target is an error if it comes after the
  seal in either order, and only one before it in both may set it.
- **Keys only.** A list or tuple element cannot be sealed with `!`, and
  `seal!` takes only a keyed value: seal the key that holds it.

Seals belong to the evaluation, not to the values: the data, its printed
form and its fingerprint do not show them. A compiled layer keeps them
(section 7.8), and data with a seal is evaluated again in full on a
reload (section 7.9). A transaction (section 10.14) writes no seals.

`#[crol(sealed)]` (section 10.13) is a schema's rule, and compares values:
setting a field to the value it has is no change there. A seal in the data
is about operations, and holds from where it is written.

---

## 6. Expressions

### 6.1 References

| Reference  | Value                                                                                   | Timing |
| ---------- | --------------------------------------------------------------------------------------- | ------ |
| `&`        | the value _below_: the current target's value before this entry applies                 | early  |
| `&self`    | the keyed value this entry is in                                                        | late   |
| `&parent`  | the keyed value around `&self`; `&parent.&parent` the one around that, and so on        | late   |
| `&super`   | the same as `&parent`: another spelling of it                                           | late   |
| `&top`     | the root entry the keyed value this entry is in belongs to: `web` anywhere inside `web` | late   |
| `&root`    | the root                                                                                | late   |
| `&default` | the Rust default of the current target (section 6.1.3)                                  | fixed  |
| `&name`    | a _bind_ or _template_ (sections 6.1.1, 6.1.2), or a resolvable's parameter (6.8)     | late   |
| `$name`    | a _constant_ the program gives (section 6.1.4)                                          | fixed  |

Any reference takes selectors: `&[0]`, `&.limits.cpu`, `&self.port`,
`&root.web<prod>`. `&.port` is the field `port` of the value below;
`&self.port` is the field `port` of the value this entry is in.

There is no implicit lookup: `&port` is never "`port` from some
enclosing scope". It names a bind or is an error, with a hint
("no bind `port` is visible; did you mean `&self.port`?").

`.&parent` is allowed only directly after `&parent` or another
`.&parent`: `&parent.&parent.port`. Elsewhere (`&self.&parent`,
`&root.web.&parent`) it is an error. `&super` is `&parent` spelled the
way a module path goes up (section 4.2), and the two may be mixed:
`&super.&super`, `&parent.&super` and `&super.&parent` are all two blocks
up. What this section says of `&parent` holds for `&super`.

**`&` binding.** Every `&` belongs to the innermost entry containing it,
and is that entry's value below:

- for a root entry, the value of the target from earlier operations
  (section 7);
- for an entry inside a block, the block's _current_ value at that
  target, at the moment the entry applies: what the start value,
  spreads and earlier entries have put there;
- for an entry inside a whole-value block that is itself an entry's
  value, the start value is empty, but `&` in its entries still sees
  through to the enclosing entry's value below. So in
  `web: Service { replicas: & + 1, .. }`, `&` is the old `web.replicas`.
  Precisely: an entry's value below is the block's current value at
  that key if it exists there, else the _outer value below_ at that
  key, where a whole-value block's outer value below is the value below
  of the entry it is the value of (and nothing if it is elsewhere, such
  as in a list).

- for an element of a tuple or named tuple in an entry's value, the
  element at the same position of the value below, if that is a tuple, or
  a named tuple of the same name; an element it lacks is missing. Below any
  other value, it is that value as a whole. So `channel: OneOf(& + ["x"])`
  adds to the list in the `OneOf` below, and `armour: Some(& + 1)` adds to
  `5` or to `Some(5)`. In a list element, `&` is the value below the list.

`&` with nothing below is _missing_ (section 6.5).

**Self and parent.** Every block has a **location**: the path where its
value ends up.

- A block that is an entry's value, or an operand of `~` or `??` there,
  is at the entry's target.
- A list element is at `[i]`; a tuple or named-tuple element is at `.i`;
  a spread's operand is at the location of the block containing it.
- A block that is a value bind's expression (section 6.1.2) is at a
  location of its own, the bind; `&parent` there is above the top level.
- A block anywhere else (an operand of `+`, for instance) has no
  location, and `&self`, `&parent` or a bind in its entries is an error.

A block has a **fixed location** when it is an entry's value or the
right side of `~` there, or a field value nested in such a block. List
elements, `??` operands and spread operands have a location, but not a
fixed one, because whether and where their entries end up depends on
evaluation. Variant entries need a fixed location (section 8.2).

`&self` is the final value at the location of the innermost block
containing the entry; for an entry at the document's top level, `self`
is the root. `&parent` is the final value at the location of the next
block out, `&parent.&parent` the one after that; going above the top
level is an error.

`&top` is the final value at the first step of that same location: the
root entry the innermost block is in, however many blocks or steps
down. It does not count blocks, so a target with several steps makes no
difference: in `web.limits: { cpu: &top.cpu_budget }` and in
`web: { limits: { cpu: &top.cpu_budget } }` alike, `&top` is `web`, where
`&parent` is the root in the first and `web` in the second. For an entry
at the document's top level there is no root entry around it, and
`&top` is an error (write `&root` or `&self`). In a value bind's block,
the location starts at the bind, so `&top` is the bind's entry the
block is in, and an error in the bind's own block.

```rust
+web: {
    host: "web",
    port: 8080,
    limits: { cpu: 2, budget: &top.limits.cpu * 100 },  // web.limits.cpu
    replicas: [{ name: &top.host + "-0" }],              // "web-0"
},
+web.probe: { url: "http://" + &top.host + ":" + &top.port },
```

**Rebinding through spreads.** An entry that a spread copies in is
evaluated at its _new_ location. `&self`, `&parent`, `&top` and binds
in it, and in the blocks nested in it, refer to the value it was copied into,
not to the one it was written in. `&` stays where the entry was written:
in a copied entry it is still the value below there. But an entry with
_nothing_ below where it was written, as in a template (section 6.1.2),
reads the value below where it lands. So `replicas: & + 1` in a template
adds to the replicas of whatever it is merged into or spread over, and a
template can be a patch: `stronger := { hp: & + 5 }`, then
`unit: & ~ &stronger`. Where nothing is below at the new location either,
`&` is missing. `&root` paths are absolute either way.

```rust
service_defaults := {
    port: 80,
    url: "http://localhost:" + &self.port,
},
+web: Service {
    ..&service_defaults,
    port: 8080,
    ..
},
```

`web.url` is `"http://localhost:8080"`; the template's own `url` stays
`"http://localhost:80"`. In the same way, a template's `&top.host` is the
`host` of the root entry it is spread into. This is what makes templates work: a template
describes its fields in terms of each other, and every value that
spreads it gets them computed from its own fields.

Locations are relative: `&parent.&parent` and binds count blocks up from
the entry, so a reference keeps pointing at the same relative place
wherever its entry is copied. Evaluation is memoized per location and
context, not per source expression (section 7.5).

#### 6.1.1 Binds

A bind names an entry, so that nested blocks can refer to it without
counting levels:

```rust
service_defaults := {
    port = port: 80,
    health: {
        probe: { url: "http://localhost:" + &port },
    },
},
+web: Service {
    ..&service_defaults,
    port: 8080,          // web.health.probe.url is "http://localhost:8080"
    ..
},
```

- **Syntax.** `name =` before an entry that sets, declares or ensures:
  `port = port: 80`, `p = +port: 80`, `p = ?port: 80`,
  `cpu = limits.cpu: 2.0`. The bind is declared without `&` and used
  with it (`&port`). A bind on a remove, a variant block, a spread or
  `..` is an error.
- **Value.** `&name` is the final value at the bound entry's target,
  read late: the same as `&self.port` written in the block that holds
  the bind. Variant context applies as for any late reference.
- **Scope** is lexical: the block that holds the bind and every block
  nested in it, anywhere in that block (before or after the bind).
  Binds are not visible in other entries' blocks, other documents or
  other layers; use `&root` for those. At the top level of a data-mode
  document, entry binds are an error: `&root.web` already names a root
  entry. At the top level of a value-mode document, a bind is visible
  in that document.
- **Names.** A bind with the same name as another visible one (in the
  same block or an enclosing one), or as a template (section 6.1.2), is
  an error; there is no shadowing. `self`, `parent`, `super`, `top`,
  `root` and `default` cannot be bind names. A bind name and a key may be the same.
- **Relative.** Like `&parent`, a bind is "_n_ blocks up, then this
  target", and follows its entries when a spread copies them
  elsewhere. A value bind (section 6.1.2) is not relative: a copied
  entry that uses one reads the value bound where the entry was
  written.
- **Variants.** A bind on a variant entry (`p = port<prod>: 80`) or
  inside a variant block (`<prod> { p = port: 80 }`) is an error; a
  bind on a base entry is read in the current context.

#### 6.1.2 Value binds and templates

`name := expr` binds a name to a value that is not stored under any
key:

```rust
service_defaults := Service {
    replicas: 1,
    port: 8080,
    limits: Limits { cpu: 1.0, memory_mb: 512 },
},

+web: Service { ..&service_defaults, image: "web:1.4", .. },
```

- **Inside a block**, a value bind is lexical, like an entry bind:
  `{ base := 8000, port: &base, admin_port: &base + 1 }`.
- **At the top level of a data-mode document**, it is a **template**:
  visible in every document of every layer, so a template defined in
  one layer can be used in later ones.
- **At the top level of a value-mode document**, it is visible in that
  document.
- **Defined once.** A value bind cannot be patched, replaced, removed or
  made conditional: a second definition of a template anywhere in the
  data set is an error, as is a value bind inside a variant block. To
  vary a value, vary the root keys that use it.
- **Late.** `&name` reads the bound value in the current context, and
  entries spread from it are evaluated where they land (rebinding,
  above). `&` in a value bind's expression is missing, since there is
  nothing below.
- **Not data.** Templates are not root keys: they are never
  deserialized, never checked against the root type, and not part of
  the fingerprint; only their effect on root values is. Tools check a
  template that has a type, from a type name or `#[type(...)]` (below),
  for unknown fields and wrong kinds, but not for completeness, since
  templates are usually partial.
- **Names** share the namespace of binds (section 6.1.1).

**Typing a value bind.** A type name types a block or a named tuple, but
a map, list, tuple or scalar has no name to write. `#[type(...)]` before
a value bind gives the bind a type, either written out or as a path into a
schema type:

```rust
pub struct Item { name: String, value: i32 }

pub struct Foo {
    bar: HashMap<String, i32>,
    baz: Vec<i16>,
    collections: HashMap<String, Vec<Item>>,
    tuple: (i32, String, String, bool),
}
```

```rust
#[type(Foo.bar)]                  // HashMap<String, i32>
some_bar := { bla: 2 },

#[type(Foo.baz.[])]               // i16
some_baz := 2,

#[type(Foo.collections.[])]       // Vec<Item>
some_col := [{ name: "item1", value: 10 }, { name: "item2", value: 20 }],

#[type(Foo.collections.[].[])]    // Item
some_item := { name: "item3", value: 30 },

#[type(Foo.tuple.2)]              // String
some_str := "hello",

#[type(BTreeMap<String, Vec<Item>>)]  // the same type as Foo.collections
more_cols := { a: [], b: [] },
```

- **Type expressions** use the Rust names of the types `crol` implements
  `Schema` for (section 10.9), so a type says what the Rust type is:

    | Written                                                                            | Schema (section 10.10)                                           |
    | ---------------------------------------------------------------------------------- | ---------------------------------------------------------------- |
    | `bool`, `char`, `()`, `i8` … `i128`, `isize`, `u8` … `u128`, `usize`, `f32`, `f64` | `Bool`, `Char`, `Unit`, `I8` … `F64`                             |
    | `String`, `str`, `PathBuf`, `Path`                                                 | `String`                                                         |
    | `Option<T>`                                                                        | `Option(T)`                                                      |
    | `Vec<T>`, `VecDeque<T>`                                                            | `List(T)`                                                        |
    | `HashSet<T>`, `BTreeSet<T>`                                                        | `Set(T)`                                                         |
    | `HashMap<K, V>`, `BTreeMap<K, V>`, `IndexMap<K, V>`                                | `Map(K, V)`                                                      |
    | `[T; n]`                                                                           | `Array(T, n)`                                                    |
    | `(A, B)`, `(A,)`; `(A)` is `A`                                                     | `Tuple([A, B])`                                                  |
    | `Box<T>`, `Rc<T>`, `Arc<T>`, `Cow<T>`                                              | what `T` is                                                      |
    | `crol::Id`, `crol::Value`                                                          | `Id([])`, `Any`                                                  |
    | `crol::IdOr<T>`                                                                    | `IdOr([], T)`: an id fits, and anything else is checked as `T`   |
    | `crol::Resolvable<K, T>`                                                           | `Resolvable(K, T)`: a resolvable, each alternative checked as `T` |
    | `Item`, `app::Item`, `Pair<u32, String>`                                           | `Named(...)`: a schema type, its instantiation for a generic one |

    The names that give the same schema type are the same type to tools:
    `BTreeMap<String, i32>` is checked as `HashMap<String, i32>` is, so which
    one a type names is for the reader. Every other name is a schema type,
    resolved like a type name (`use` applies, section 4.1). A name in the
    table wins over a schema type of that name (one called `Vec`, or a serde
    rename to `String`); `use(path as Alias)` reaches that type. `crol::Id`,
    `crol::IdOr` and `crol::Value` are written with their path, so that a
    schema type called `Id`, `IdOr` or `Value` keeps its name. The same type expressions are what
    a `use` writes as type arguments.

- **Steps** go into a type, to the type a value at that step has:
    - `.field`: a field of a struct or struct variant, by its serde name.
    - `.0`, `.1`, …: an element of a tuple, tuple struct or tuple variant.
    - `.[]`: an element of a list, set or array, or a value of a map. A map's
      keys have no step; write their type out.
      Every step looks through what serde makes transparent (`Box` and the
      like, `#[serde(transparent)]`), newtypes and `Option`, so
      `Foo.limits.cpu` works for a `limits: Option<Limits>`. A path whose last
      segment is a variant of the enum the rest names (`Shape::Circle`) is that
      variant, and must be followed by a step: `Shape::Circle.radius`,
      `Shape::Rect.0`. Where the whole path also names a type, it is that
      type. A path always starts at a type, never at a root key or
      a field of the data, so it says the same in every layer.
- **Path or type.** A path follows the Rust type when it changes; a type
  written out stays as written, and a template checked against an old type
  goes on passing where it is defined. A path fits a template meant for a
  place in the schema, a written type one that stands on its own.
- **Where.** On any value bind: a template, or a value bind in a block or
  a value-mode document. One `#[type(...)]` per bind, on its own line or
  before the name on the same line. On anything else it is an error, as
  is any entry attribute but `#[type(...)]` and `#[scope]` (below).
- **For tools only.** The loader and the evaluator ignore it, as they
  ignore a `use` without `as`: it changes no value and nothing that is
  deserialized, compiled (section 7.8) or fingerprinted. Tools check the
  bind's value as a value of that type, by the rules for templates
  (above), and use the type for completion and hover in the value. A
  type name in the value that does not fit the bind's type, such as
  `#[type(Foo.bar)] t := Service { ... }`, is reported. A type that names
  nothing, or a step the type has not, is reported too, and the bind is
  then checked as if it had no type.
- **Where it is used.** What a template computes is checked where it
  lands, as part of the root value it lands in (section 10.9), against the
  type of that place. Tools also warn where a template with a type is used
  as a whole value at a place of another type: as the operand of a spread,
  of `~`, `~^` or `??`, or as the value of an entry, an element or a
  payload. Types are the same through `Option`, newtypes and
  `#[serde(transparent)]`. A place whose type is not known, such as an
  operand of arithmetic or a root value of an enum type whose variant the
  data does not say, is left alone.

**Scopes in the data.** `#[scope]` before an entry or a value bind marks
its value as a scope for ids (section 3.2), where the schema does not, or
there is none:

```rust
services: {
    #[scope]
    staging: {
        db: Postgres { host: "staging-db" },
        web: Service { depends_on: [@db] },   // staging.db, not a root `db`
    },
}
```

- **A flag on the value.** It sets the scope flag of the keyed value
  (section 3.1), which follows the rules of the defaults flag: a block
  written there carries it, a spread and `~` OR it in, so a template
  marked `#[scope]` makes a scope wherever it is spread, and a value that
  replaces it starts without it. A patch below it (`staging.db.host: ...`
  in a higher layer, or `staging: & ~ { ... }`) leaves it, and a whole
  value (`staging: { ... }`) replaces it.
- **Where.** Before an entry that sets a value (`key:`, `+key:`, `?key:`,
  `^key:`), at the root, in a block or in a variant block, and before a
  value bind, with or without `#[type(...)]`. In a variant block it marks
  the value in that variant's contexts only. One `#[scope]` per entry, on
  its own line or before the target on the same line. Before a remove, a
  spread or a variant block it is an error.
- **Errors.** On a value that is not a keyed value, it is an error where
  the attribute is written: `#[scope]: only a keyed value can be a scope`.
- **With the schema.** A value is a scope if its flag or its type says so;
  data cannot unmark a type the schema marks.
- **Loaded.** Unlike `#[type(...)]`, `#[scope]` is read by the loader: it
  changes what ids resolve to, so compiled layers keep it (section 7.8),
  and it is part of identity and the fingerprint (section 3.3, appendix
  B).

#### 6.1.3 Defaults

`&default` is the value the target would have by default in Rust (here
for a `Service` with `#[serde(default)]` and `#[crol(defaults)]` on the
struct):

```rust
+web: Service {
    ..&default,                       // every default, written out
    replicas: &default * 2,           // twice the default
    limits: &default ~ { cpu: 2.0 },  // the default limits, one field changed
},
```

- **Which default.** The target's type is found from the nearest
  enclosing type name and the schema: in `web: Service { limits: { cpu:
&default }, .. }`, it is the default of `Service`'s field `limits`, field
  `cpu`. A field's default is its own `#[serde(default)]` or
  `#[serde(default = "...")]` if it has one, else the field's value in
  the struct's default (`#[serde(default)]` on the struct). At a type
  name itself (`..&default` directly in `Service { }`), it is the
  struct's whole default value. Selectors apply as usual:
  `&default.limits.cpu`. With no type name around it, a target in data
  starts at the root type: where that is the whole document (section 4.1), a
  root key is the first field (`retries: &default + 1` is the default of the
  root struct's field `retries`); where it is the type of each root value,
  the fields start below the key.
- **Where defaults come from.** From the schema (section 10.9), which
  records them for types with `#[crol(defaults)]`. The loader needs the
  schema for this: `CrolComposer::schema(crol::schema::build::<Definition>())`.
  Tools read them from the schema file they check against: the CLI from
  `--schema`, the project's, or the one the documents name, and the language
  server from the project's for a layer, and for a document on its own from
  the one it names (section 12.5). Value mode has no defaults.
- **Missing.** A field without a default, a type without recorded
  defaults, or a target whose type cannot be found makes `&default`
  _missing_, so `&default ?? 1` falls back (section 6.5). Without a
  schema at all, and in value mode, `&default` is an error.
- **Fixed.** Defaults depend neither on layers nor on the context, so
  `&default` is evaluated once per target and never takes part in a
  cycle.

`..` and `..&default` differ in when defaults are filled in: `..` leaves
fields out and lets serde fill them while deserializing; `..&default`
writes them into the evaluated data, where `crol eval` and the language
server show them.

#### 6.1.4 Constants

`$name` is a **constant**: a value the program gives, not the data. It is
how data depends on what is known only when the program runs:

```rust
let services: BTreeMap<String, Service> = CrolComposer::new()
    .load(Path::new("data/base"))?
    .with_variant("prod")?
    .with_constant("foo_count", 42)?
    .with_constant("limits", Limits { cpu: 2, memory_mb: 512 })?
    .compose()?;
```

```rust
+web: Service {
    replicas: $replicas ?? 1,           // an optional input with a default
    limits: Limits { ..$limits, cpu: 4 },
    port: $ports[0],
},
web.replicas: & + $foo_count,
```

- **Syntax.** The name follows `$` directly (section 2.5), and nothing is
  a keyword after it: `$root` is a constant named `root`. `true` and
  `false` are reserved everywhere (section 2.3), so `$true` is an error. Selectors work as
  on any reference: `$limits.cpu`, `$ports[0]`, `$pair.1`. Constants have a
  sigil of their own, so a constant never clashes with a bind or template
  (`&name`), which come from the data.
- **Where.** In any expression, templates and value binds included, in both
  modes. Not as a key or target, in a path's accessor (`&root.x[$k]`), in a
  condition, in a document attribute or as a bind name: keys and chains are
  fixed when a document is read (section 7.2), so they cannot depend on a
  value given at run time.
- **Fixed**, like `&default` (section 6.1.3): the same value in every layer
  and every context, evaluated once and never part of a cycle. A variant
  selector on it (`$x<prod>`) is an error (section 8.4). It is not `&`, so
  `field: $x` is a definition and `field: & + $x` a patch (section 7.2).
- **The value** is what `crol::to_value` makes of the Rust value (section
  10.8), placed where `$name` is written, which errors point at. A struct
  keeps its type name, so `..$limits` and `& ~ $limits` follow the usual
  rules for type names (section 6.4), and a `crol::Id` is an id, resolved
  where it lands (section 3.2). A value from the program has no seals,
  defaults flag or scope flag.
- **Not given.** A constant the program does not give is _missing_
  (section 6.5), so `$replicas ?? 1` is an optional input with its default
  in the data. Without `??` it is an error, "no constant `replicas` was
  given", with the names given that look like it.
- **Declared.** A schema may declare the constants the program gives, each
  with its type (section 10.9). A declared constant must be given, whether
  or not the data uses it and whatever `??` is around it: composing
  reports "the schema declares constant `replicas`, which was not given"
  once, and uses of it fail quietly (section 7.7). The language server,
  which has stand-in values rather than the program's, warns at the use
  instead (section 12.5). A value that does not fit
  the declared type is an error where it is given.
- **An input.** Constants are an input of evaluation, as layers and options
  are (section 7.6). They are not in the fingerprint themselves, as templates
  are not; their effect on values is. A compiled layer keeps `$name` by name,
  so one `.crob` file serves any constants (section 7.8).

### 6.2 Operators

From tightest to loosest:

| Level | Operators                              | Associates |
| ----- | -------------------------------------- | ---------- |
| 1     | postfix `.field`, `.0`, `[key]`, `<v>` | left       |
| 2     | unary `-`, `!`                         | right      |
| 3     | `*`, `/`, `%`                          | left       |
| 4     | `+`, `-`, `\|` (add to a list)         | left       |
| 5     | `~`, `~^` (merge)                      | left       |
| 6     | `??` (fallback)                        | left       |

Parentheses group. `&-1` is `&` minus 1, `-&` negates `&`, and `!&`
inverts it.

A unary `-` directly before an integer or float literal is folded into
the literal, so `-170141183460469231731687303715884105728` (`i128::MIN`)
is valid, and so is the accessor `[-1]`.

Postfix selectors apply to any expression: `(&root.a ~ { b: 1 }).b`,
`[1, 2][0]`.

### 6.3 Arithmetic and concatenation

| Operands                                          | `+`                                           | `-`                                                | `*`       | `/`                            | `%`                              | unary `-` |
| ------------------------------------------------- | --------------------------------------------- | -------------------------------------------------- | --------- | ------------------------------ | -------------------------------- | --------- |
| integer, integer                                  | add                                           | subtract                                           | multiply  | divide, truncating toward zero | remainder, sign of the left side | negate    |
| float, float                                      | add                                           | subtract                                           | multiply  | divide                         | remainder (`fmod`)               | negate    |
| integer, float (either order)                     | as floats                                     | as floats                                          | as floats | as floats                      | as floats                        |           |
| string, string                                    | concatenate                                   |                                                    |           |                                |                                  |           |
| string, integer/float/char/boolean (either order) | concatenate the formatted value (section 6.6) |                                                    |           |                                |                                  |           |
| list, list                                        | concatenate                                   | remove every left element equal to a right element |           |                                |                                  |           |

`a | b` takes two lists too: it is `a` with each element of `b` that is
not equal to one already in it added at the end, in order, so
`["a", "b"] | ["b", "c", "c"]` is `["a", "b", "c"]`. It never removes
an element: `["a", "a"] | ["a"]` is `["a", "a"]`. Equality is that of
`-` (section 3.3): `1` and `1.0` are not equal. On anything but two lists
`|` is an error.

- Integer overflow (outside `i128`) is an error. Integer division or
  remainder by zero is an error.
- A float result that is not finite (division by zero, overflow) is an
  error.
- Converting an integer to a float rounds to nearest, ties to even.
- Lists only take lists: `tags: & + ["x"]`, `tags: & | ["x"]`. A single
  element is an error, because without types `[[1]] + [2]` could not tell an element
  from a list to append.
- Any other combination is an error naming both kinds.

`!x` inverts a boolean, and is an error on anything else. It is not a
condition: nothing in an expression branches on the result. Comparisons are
macros (section 6.7), and a condition can compare only a resolvable's
parameters (section 6.8), never evaluated data.

### 6.4 Merge `a ~ b`, `a ~^ b`

`b` is normally a block (a patch), and section 5.2 gives the rules.
`~` merges at any depth, and `~^` only at the top level. In general:

| `a`                  | `b`                                    | Result                                                                                                |
| -------------------- | -------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| keyed value          | block                                  | the block applied with `a` as its start value                                                         |
| keyed value          | other keyed value (e.g. `& ~ &root.x`) | each of `b`'s entries applied over `a`, below, plus its defaults and scope flags and defaulted fields |
| named tuple `N(...)` | named tuple `N(...)`                   | `b`, each element merged with `a`'s at its position, as an entry with a key `a` holds                 |
| unit name `N`        | unit name `N`                          | `N`                                                                                                   |
| anything else        |                                        | error; use `:`, `+`, `-` or a path                                                                    |

- If both sides have a type name they must be equal, else it is an
  error ("cannot merge `Service` with `Limits`"). This also rejects
  merging different enum variants; replace them with `:` instead. It
  holds for the two operands of `~`, not for the values nested in them,
  where a value of another type replaces (section 5.2).
- The result's type name is `a`'s, or `b`'s if `a` has none.

With `~`, an entry of `b` over a key that `a` holds merges: where both
values are keyed and their type names agree, the same way, at any depth,
and otherwise `b`'s value replaces. An entry written `^key` in `b`
replaces. With `~^`, every entry of `b` replaces, and a named tuple is `b`.
A spread is the same as `~` (section 5.2).

So `Some({ x: 1, y: 2 }) ~ Some({ x: 5 })` is `Some({ x: 5, y: 2 })`, and
`Rgb(1, 2, 3) ~ Rgb(4, 5)` is `Rgb(4, 5)`: the elements of `b` decide how many
there are, and values that are not keyed replace.

### 6.5 Fallback `a ?? b`

`a ?? b` is `a`, unless evaluating `a` fails because a value is
_missing_, in which case it is `b`. Missing means:

- `&` with nothing below;
- a reference whose path does not exist (a key, field, index or variant
  value that is not there);
- a spread of a missing value;
- `&default` where no default is recorded (section 6.1.3);
- a constant the program did not give (section 6.1.4), unless the schema
  declares it.

Any other error in `a` (wrong kinds, overflow, a cycle, a type name
mismatch) is reported, not caught.

`a` is checked _to its own level_: evaluation is lazy (section 7.5),
and a missing value inside one of `a`'s entries or list elements is not
caught here; put the `??` inside, where the value is. Examples:

```rust
counter: & + 1 ?? 1,                       // counts from 1
web: & ~ { replicas: 2 } ?? Service { replicas: 2, .. }, // patch, or create
port: &root.settings.port ?? 80,
tags: & | ["x"] ?? ["x"],                  // add to the list, or start it
```

`??` binds more loosely than any other operator, so `& + 1 ?? 1` is
`(& + 1) ?? 1`.

### 6.6 Formatting values into strings

`"port " + 8080` is `"port 8080"`. Integers format in decimal. Floats
use the shortest representation that reads back as the same value, with
`.0` added if it would otherwise look like an integer (`1.0`, `0.1`,
`1e30`), as Rust's `{:?}` does. Chars insert
the character; booleans `true`/`false`. Other kinds (ids, lists, keyed
values) are an error; write `"..."` around an id's text if needed.

---

### 6.7 Macros

A macro is written `name!(arguments)`. There are fourteen: seven on
numbers, six comparisons and `seal!`. A file cannot define more:

| Macro                                                  | Result                                                             |
| ------------------------------------------------------ | ------------------------------------------------------------------ |
| `round!(x)`                                            | `x` to the nearest integer, ties away from zero                    |
| `floor!(x)`                                            | the largest integer not above `x`                                  |
| `ceil!(x)`                                             | the smallest integer not below `x`                                 |
| `round!(x, step)`, `floor!(x, step)`, `ceil!(x, step)` | the same, to a multiple of `step`                                  |
| `clamp!(x, min, max)`                                  | `x`, kept between `min` and `max`                                  |
| `min!(a, b, ...)`                                      | the smallest of two or more numbers                                |
| `max!(a, b, ...)`                                      | the largest of two or more numbers                                 |
| `abs!(x)`                                              | `x` without its sign                                               |
| `eq!(a, b)`, `ne!(a, b)`                               | whether `a` and `b` are equal, or not                              |
| `lt!(a, b)`, `le!(a, b)`, `gt!(a, b)`, `ge!(a, b)`     | whether `a` is below, at most, above or at least `b`               |
| `seal!(value)`                                         | `value`, a keyed value, with everything in it sealed (section 5.4) |

Without a `step`, `round!`, `floor!` and `ceil!` return an integer, and are
errors when the result does not fit one; an integer argument is returned as
it is. So `hit_points: round!(& * 1.1)` stays an integer. With a `step`, the
result is a multiple of it, rounded the same way: `round!(17, 5)` is `15`,
`floor!(-17, 5)` is `-20`, `floor!(7.3, 0.25)` is `7.25`. An integer `step`
gives an integer, computed exactly when `x` is an integer too, and a float
`step` gives a float, `(x / step)` rounded and multiplied by `step`, with a
zero always positive, so `round!(7, 0.5)` is `7.0`. A `step` that is not
above zero is an error. A float `step` is only as exact as float division:
`0.1` is not exactly a tenth, so `floor!(0.3, 0.1)` is `0.2`, as CSS's
`round()` gives too. Steps that are powers of two, like `0.25`, are exact.

`clamp!`, `min!` and `max!` of integers are an integer, and with any float
among their arguments they count as floats, as arithmetic does. A `clamp!`
whose `min` is above its `max` is an error. Of equal arguments, `min!` and
`max!` keep the first, so `max!(-0.0, 0.0)` is `-0.0`. `abs!` keeps an
integer an integer, and is an error when the result does not fit one
(`abs!` of the lowest `i128`).

Any argument of these seven that is not a number is an error naming its
kind, and so are a wrong number of arguments and a name that is no macro.
Arguments are evaluated as operands of an arithmetic operator are. The
results are exact, or IEEE 754 operations, so they are the same on every
platform (section 7.6); for that reason there are no macros for powers,
logarithms or trigonometry. `seal!`'s argument is evaluated where the macro
is, as the entry's value, so that it can refer to its place.

The comparisons give a boolean: `is_heavy: ge!(&level, 1)`. Integers compare
with integers and floats with floats, and an integer with a float as floats,
as arithmetic counts them (section 6.3); strings and chars compare by code
point, and booleans with booleans, `false` below `true`. Any other pair is an
error naming both kinds, so `eq!(1, "1")` is an error rather than `false`.
Every comparison is a macro, so that `<` always starts a variant selector
(section 9); a condition compares a resolvable's parameters with operators
instead (section 6.8), as a condition is not an expression.

### 6.8 Resolvables

Some values need more context before they have a final value, such as a
unit's stats at each upgrade level. A variant cannot say this, as every unit
has a level of its own at the same time. A **resolvable** is a value written
once for every combination of a few bounded **parameters**:

```rust
+artillery: \level in 0..3, elite -> Unit {
    name: "Artillery",
    hit_points: 120 + &level * 30,
    speed: 1.0,
    is_heavy: ge!(&level, 1),
    name<(level >= 1)>: "Hvy Artillery",
    speed<elite & (level == 2)>: & * 1.1,
    name<(level >= 1) & civ_x>: "X Hvy Artillery",
},
```

Every alternative is evaluated with the data; the program picks one, as a
`crol::Resolvable` (section 10.15):
`defs.units["artillery"].resolve((1, true))`.

**The header.** `\` starts a resolvable and `->` ends its header; the body
after it is any expression, evaluated once for each alternative, and like
`??` it binds more loosely than any operator. The parameters are separated by
commas, each **bounded** by alternatives joined with `|`, as in a Rust
pattern:

- integers: values and ranges, `level in 0..3`, `level in 0..=2`,
  `level in 0..10 | 20`, `x in -2..2`;
- strings: values, `kind in "a" | "b"`;
- a boolean: `elite` on its own, which is `false` and `true`; `elite in true`
  narrows it to one value.

A parameter's values are of one kind. Overlapping alternatives (`0..10 | 5`,
`"a" | "a"`), an empty range (`3..3`), alternatives of different kinds
(`0..2 | "a"`), floats and chars are errors. `in` is a keyword only in a
header. The **domain** is every combination of the parameters' values, the
first parameter varying slowest, each in the order written and each range
ascending: `\level in 0..2, elite` is `(0, false)`, `(0, true)`, `(1, false)`,
`(1, true)`. It is the order of `iter()` and of what a writer writes (section
10.8). A resolvable has at most 4096 alternatives, and a range at most as
many values (section 7.7).

A parameter named like a variant, a bind, a template or another parameter of
the header or of a resolvable around it is an error; `self`, `parent`,
`super`, `top`, `root` and `default` cannot be parameter names.

A resolvable is allowed wherever a value is: a root entry, a field, a list
element, a template, the operand of a reference, in both modes. Its body is
at the resolvable's location (section 6.1), so a block there keeps a fixed
location and lifts its variant entries.

**Reading a parameter.** In expressions a parameter is a reference, in the
namespace of binds: `&level`. Like a bind it is visible in the body and in
every block nested in it, and nowhere else. Its value is the current
alternative's. `$` stays for constants (section 6.1.4).

**Conditions on parameters.** Inside `<...>`, a parameter is named bare, as a
variant is, and a boolean parameter is a condition on its own: `<elite>`,
`<elite & !civ_x>`. A **comparison** is a parenthesised atom of a condition,
equality included: `<(level == 2)>`, `<(level >= 1) & civ_x>`,
`<(kind != "a") | elite>`. The parentheses keep `>` from closing the
selector; `(a | b)` without a comparison operator stays a group. The
operators are `==`, `!=`, `<`, `<=`, `>` and `>=`, and they do not chain. The
operands are parameters, literals and constants, with `+`, `-`, `*`, `/`, `%`
and parentheses: `(level + 1 >= $max_level)`. They compare as the comparison
macros do (section 6.7). There are no data references in them (`&root.x`, a
bind, a template), since which entries apply must not depend on evaluated
data.

- **Specificity.** A parameter on its own and a comparison each count 1, like
  a variant with no parent; `&` adds up, and `|` and `^` take the lower
  (section 8.3). Of equal specificity, source order decides, as for variants.
- **Variants** and parameters mix freely: an entry applies where the context
  and the alternative both make its condition hold.
- **Where.** A condition on parameters is lifted out of a block whose
  location is fixed, as a variant entry is, and ordered with the key's other
  conditional operations by specificity (section 8.3). In a block whose
  location is not fixed, as in a template, a list element or a value-mode
  document, a condition on parameters alone is allowed, and its entry stays
  in the block: it applies after the block's other entries, in the
  alternatives where it holds, by specificity. A condition there that names
  a variant is the error it always was (section 8.2).
- Outside the body of a resolvable that has the parameter, such as a patch in
  a later layer, a parameter is compared, `<(elite == true)>`: a bare name
  there is a variant.

A comparison whose operands cannot be compared (`(level == "a")`, with
`level` an integer) is an error where it is evaluated, and the entry does not
apply.

**Layers and patches.** A resolvable's value at its target in a context is the
resolvable whose **last header** in the chain of that target decides the
alternatives; each alternative is that target's chain applied in the
alternative.

- A patch without a header (`artillery: & ~ { ... }`, `artillery.armour: 3`,
  `artillery.name<(level == 1)>: "..."`) keeps the resolvable's parameters,
  and applies in every alternative its condition holds in.
- A later layer may change the header in any way: widen, narrow, add, remove
  or rename parameters, `artillery: \level in 0..4 -> & ~ { ... }`. `&` in
  its body is the value below in that alternative, and an alternative the
  earlier header did not have gets the earlier chain evaluated with that
  parameter value: in `level == 3`, the first header's body is evaluated with
  `&level` 3.
- Under the last header, an entry whose condition names a parameter the
  alternative does not have does not apply; tools warn of an entry that can
  no longer apply anywhere (section 12.5). A `&level` whose parameter is gone
  is an error, where it is evaluated.
- A plain value written over a resolvable replaces it, header and all; a
  resolvable written over a plain value makes it one, `&` being the plain
  value in every alternative: `u: \n in 0..3 -> & + &n`.

**Using a resolvable.** An operation that needs a resolvable's value, not
just the resolvable, is done in each of its alternatives: `&root.artillery +
1`, `&root.artillery.name`, `{ ..&unit_template }` or a merge over it. The
value at the nearest location around the operation is then a resolvable over
the same parameters, each alternative evaluated at that location in the
alternative. So `+label: &root.artillery.name` makes `label` a resolvable
over `level` and `elite`. Where the operation has no location of its own,
as in a value bind inside a block, it is an error. Inside an alternative, a
resolvable whose parameters that alternative gives is resolved at the same
values, wherever it comes from: in `+sum: \l in 0..2 -> &root.a + &l`, with
`a` a resolvable over `l`, each alternative reads `a` at its own `l`. A
resolvable over other parameters stays one, nested in the alternative.

**Evaluation.** An alternative is evaluated as a context is (section 8): its
cells are its own, references in it are late as ever, and they see the
alternative. Every alternative of every resolvable is part of the evaluated
data, its fingerprint (appendix B) and what is checked against a schema.
Identical alternatives are kept once. A compiled layer keeps headers and
conditions as written (section 7.8).

## 7. Layers and evaluation

### 7.1 Layers

A **layer** is a named, ordered set of documents. The application loads
layers in priority order: later layers apply over earlier ones. Each
document in a layer has a path relative to the layer, with `/`
separators. A layer is one of:

- a directory: every `*.crod` file below it, recursively. Symbolic links
  are followed; hidden files and directories (name starts with `.`) are
  skipped. A `*.crol` file below it that is not hidden is an
  error, however deep, so that a layer never quietly lacks a document
  (section 4); the project file is the exception (section 12.4). Files of
  other extensions are not documents, and are ignored;
- one file, which must not be `.crol`;
- in-memory documents, `CrolLayer::from_sources(name, [(path, text), ...])`,
  for tests, editors and embedded data, always data mode;
- what a file loader (section 10.7) holds under a module path: one
  document, or the documents it lists below a directory, each held to
  section 4 by its `SourceId`.

`CrolComposer::load` (section 10.7) takes a module path (section 4.2) or
a file system path naming a file or a directory, and names the layer
after what it was given (`::data::base`, `data/local`). With
`CrolConfig::load_extends`, the `extends` of a layer's documents
(section 4.1) are loaded before it, as layers of their own, in document
order.

Documents in a layer are in **folder order**:

- A folder's own documents come before those of its subfolders, at any
  depth.
- Among the documents of one folder, and among its subfolders, an
  `#![extends(...)]` that names documents of the same layer (section 4.1)
  puts them first: at the deepest folder that holds both, the document or
  subfolder that holds what is named comes before the one that holds the
  document with the `extends`.
- Otherwise documents, and subfolders, go by name, comparing the UTF-8
  bytes.

So `units/bomber.crod` comes before `units/empire/bomber.crod` and
`units/rebels/bomber.crod`, and those two by name, unless one extends the
other. Two documents are **in order** when one is in a folder that holds
the other's, or `extends` puts one before the other, directly or through
others; the order of names alone does not count (section 7.2).

Errors: `extends` that put documents or subfolders of one folder in a
cycle; an `extends` that names the folder holding its document, or puts a
subfolder before a document of the folder; two documents with the same path
in one layer. Of several paths with a wrong extension, the first by name is
the one reported.

### 7.2 Chains

Reading turns every document into operations and groups them in
**chains**. There is one chain per root key. An operation holds its
entry kind, its condition (none for base operations, section 8.2), its
path (from the root key), its expression unevaluated, its span and its
layer.

Root entries are classified as follows:

- A **definition** is a root entry (no path) that is a declare, an
  ensure, or a set whose expression does not use the value below. An
  expression _uses the value below_ when it contains a `&` bound to the
  entry, including `&` in the entries of a whole-value block that is
  the entry's value, and in the left operand of `~` (section 6.1).
- Everything else is a **patch**: path entries, removes, and sets that
  use the value below (`web: & ~ {...}`).

Within one layer, a chain's operations are ordered:

1. the layer's definition of the key, if any;
2. its patches, in document order, then in order within each document.

Layers then follow each other in load order. A layer may hold at most
one definition per chain: two, in one file or in two, are an error
naming both. Patches to one root key from two documents of one layer
that are not in order (section 7.1) are an error, naming both, when they
meet: both are base operations, or conditional ones of one specificity
(section 8.3), and their conditions can hold together in a valid context
(where the variants make more than 65,536, in an evaluated one). Their
order would depend on the names of the files. Put one in a folder below the
other's, have one `extends` the other, or give them conditions that never
hold together: declare the variants that exclude each other as one group
(section 8.1), as `Discrete` variants can all hold at once.

These rules order the base operations, and the conditional operations
within one specificity (section 8.3). For definitions, conditional
operations count per condition.

### 7.3 Early and late references

- `&` is **early**: it is the result of the chain's earlier operations
  (or, inside blocks, of the block's earlier steps).
- Every other reference (`&self`, `&parent`, `&top`, `&root`, binds) and every
  spread of one is **late**: it reads the **final** value at that path,
  after all layers, in the current variant context (section 8).

So when a later layer changes `database.port`, every
`&root.database.port` sees the change, wherever it was written.

### 7.4 Applying a chain

Let `v` be _missing_. Apply each operation in order:

| Operation                   | Result                                                                      |
| --------------------------- | --------------------------------------------------------------------------- |
| declare `+k: e`             | error if `v` exists; else `e` evaluated (`&` missing)                       |
| set `k: e`, replace `^k: e` | `e`, evaluated with `&` = `v`                                               |
| ensure `?k: e`              | `v` if it exists; else `e` (`&` missing)                                    |
| remove `-k`                 | error if `v` is missing; else missing                                       |
| remove if set `-?k`         | missing                                                                     |
| path entry `k.p…: e`        | error if `v` is missing; else `v` with the path entry applied (section 5.1) |

The key's final value is `v` after the last operation. If it is missing,
the key does not exist.

The root has the two marks a block has (section 5.2), for a root struct
(sections 4.1, 10.3), found in each context apart from the chains:

- **`..` at the root** sets its defaults flag. There is no operation that
  replaces the root, so every `..` reaches the final value: the flag ORs over
  all layers and documents. In a root variant block it holds in the contexts
  where the condition does (`<prod> { .. }`), and a `..` outside one holds in
  every context. It takes part in no chain, is no key, and has no order. It
  needs a variant to be declared or found as any condition does (section 8.1).
- **A key whose chain ends in a remove** is in the root's defaulted keys, as a
  field removed with `-field` is in a block. An operation after it that sets
  the key takes it out, as in a block. A key is in them per context: `<prod> {
-retries }` only in `prod`.

Both belong to the composed root. `&root` reads keys, and a spread of it passes
them on like any other (section 5.2); nothing else about keys changes. A `..`
says nothing to a root type that is not the whole document, and neither mark
is an error there.

### 7.5 Laziness and cycles

Evaluation is lazy and memoized. A value is computed when something
needs it, and then kept.

Each value has two levels:

- its **shape**: its kind, type name and, for keyed values, its keys,
  defaults flag and defaulted fields; for lists and tuples, their
  length. Id keys are in it as what they name (section 3.2), so the shape
  of a value with id keys needs the shapes of the scopes around it;
- its **contents**: the values of its entries and elements, each lazy
  in turn.

Operations need only what they use:

| Needs the shape of its operands                                   | Needs the full value of its operands                           |
| ----------------------------------------------------------------- | -------------------------------------------------------------- |
| `~`, spreads, selectors, path entries, `??` (left side), list `+` | arithmetic, string concatenation, list `-` and `\|` (equality) |

The application deserializing a value needs its full value.

A value whose computation needs itself, at the same level, is a
**cycle**, an error that lists every reference in it with its span.
Because levels are separate, this is fine:

```rust
+web: { port: 80, url: "http://x:" + &self.port },  // url needs port, not url
```

and this is a cycle (the shape of `a` needs the shape of `a`):

```rust
+a: { ..&self.b, b: {} },
```

### 7.6 Determinism

Evaluating the same layers, with the same options and constants (section
6.1.4), gives the same data on every platform:

- No operation reads the environment, the clock, the file system (after
  loading) or randomness. What the program knows at run time comes in only
  as constants, which it gives before evaluating. File loaders (section 10.7) run while loading
  and never during evaluation: the layers hold the text they gave.
- Integer arithmetic is exact or an error. Float arithmetic is IEEE 754
  binary64 with round-to-nearest-even and no fused multiply-add; float
  literal parsing is correctly rounded (`f64::from_str`).
- Keyed values keep insertion order, and the order of operations is
  fixed by section 7.2. No hash-map iteration order is observable.

**Fingerprint.** `CrolData::fingerprint()` is the BLAKE3-256 hash of the
canonical encoding of all evaluated data: every key in root order with
its base value, then each evaluated context (section 8.1) with the keys
whose value differs from the base. The canonical encoding is defined in
appendix B. It is taken over evaluated values, so two data sets with
different sources but the same values have the same fingerprint, and any
difference in values (or in the library version's behaviour) shows as a
mismatch. Constants are not in it, as templates are not; the values they
give are, so the same sources with other constants have another
fingerprint. A value document has a fingerprint too, over its one value, as
`crol fingerprint` prints it (section 11).

`CrolData::key_fingerprints()` gives a BLAKE3-256 hash for each root key,
over its value in the base and in each evaluated context where it differs
from the base. Where the fingerprints of two data sets differ, these say which
keys do (`crol::changed_keys`), so that a program can name them. They
are not part of the data's fingerprint.

### 7.7 Errors and recovery

Errors do not stop evaluation. A value that fails is _poisoned_; values
that need it are poisoned too, and report only "depends on a value that
failed" at debug level. Evaluating everything therefore reports every
independent error once. Each diagnostic has:

- a message, starting with the operator or entry that failed:
  `+: cannot add a string to a list`;
- a primary span (file, line, column, layer), or none for a diagnostic
  about no place in a file, which is shown without one (in JSON, its
  `file`, `line` and `column` are `null`);
- secondary spans (the entry that set a key that a `+` collides
  with, every reference in a cycle, both definitions in a layer);
- the evaluation context: `while evaluating web<prod>.limits.memory_mb`.

**Limits.** So that no input can crash or stall a loader or editor,
reading and evaluation have fixed limits, each an error when exceeded:

- nesting in a document (brackets, prefix operators, chains of binary
  operators): 256 levels;
- references being evaluated inside one another (a chain of late
  references, each needing the next): 128;
- an evaluated value nesting deeper than 256 levels, or containing a
  copy of itself, as `x: { ..&root }` does: the copy holds `x`, which
  holds another copy, without end. It is reported as a cycle; removing
  the entry stops it (`x: { ..&root, -x }` is fine);
- 2 000 000 values computed in one evaluation;
- a resolvable of more than 4096 alternatives, or a range in its header of
  more than 4096 values (section 6.8);
- one entry standing for more than 256 conditional operations: `+`
  lists multiply through nesting, so `<a + b> { <c + d> { x: 1 } }` is
  four, and nine such levels are 512.

The limits are part of the format: a later version may raise them, but
never lower them.

### 7.8 Compiled layers

A `.crob` file is a layer lowered ahead of time, for data that does not change
between loads, such as generated data. Loading one skips parsing and lowering. It
evaluates exactly as the layer's documents do, and has the same fingerprint.

`crol compile <layer>` writes one, and so does `CrolLayer::to_binary`. A path
to a `.crob` file is a layer, as a directory or a `.crod` file is, and
`CrolLayer::from_binary` reads one from bytes. A module path names one only if
it names no `.crod` file or directory: text comes first, so a compiled file
beside its source cannot hide a change. A `.crob` file in a layer's directory
is an error, like a `.crol` file there (section 4).

- **It holds the documents' text** beside what they lowered to, all compressed
  with LZ4, which costs milliseconds to read and makes the file a quarter of
  the size: errors and
  `crol explain` point into it, `CrolData::reload` of a document in the layer
  falls back to the text for that layer, as it does for every layer without
  `CrolConfig::keep_lowered`, which saves memory, and tools that want a syntax tree parse
  it. A layer's `schema.crod` is kept and read as ever.
- **`reload` keeps the same for a text layer.** With `CrolConfig::keep_lowered`, the
  first reload that a text layer is not part of keeps what it lowers to, if it could be
  compiled, and later ones read that instead of parsing it, until it changes. What
  such layers decode to is kept as well, so a reload decodes them only when one of them
  changes. Each document of a text layer is lowered on its own, with templates found by
  name when the documents are put together, and what it lowers to is kept, so a reload
  parses and lowers only the documents that changed. This changes nothing but the time: a layer that uses a template of another layer stays
  text, since it is what a template reaches that decides what it means.
- **It stands alone as far as templates go.** A layer can be compiled only if
  it uses no template of another layer. Layers above it see its templates, as
  they would in text, and one defined twice is an error.
- **`#![extends(...)]` is followed from the text**, as ever.
- **It says what it was made from.** Its header holds a hash of the layer's
  documents, by path and text. `CrolLayer::compiled_in(bytes)` says whether a
  file was made from just the documents of a layer read as text, by a version that
  reads it, so that a loader can tell a stale file without compiling.
- **A file is not trusted.** A hash catches damage, and a file of another format
  version is refused. What a file says it unpacks to is limited by its own
  size. Reading checks that every id is in range, that an
  expression holds only earlier ones, how deep expressions nest, and that every
  span is in its document, so that no file can make loading panic or loop.

A file keeps constants by name, never their values, so one compiled layer
serves any constants (section 6.1.4). A file keeps ids as written, with every key and whether they start from the
root, id keys among them, and the scope flags `#[scope]` gives (section
6.1.2): ids are resolved when the data is loaded, not when it is compiled.

The format is not stable before 1.0. A file says its version, `binary::FORMAT`, and
is compiled again when that changes.

### 7.9 Evaluating again

`CrolData::reload` (section 10.7) evaluates again only what a change can
reach. It gives exactly what evaluating everything again gives, order and
fingerprint included; only the time differs.

- **The keys evaluated again** are those with an operation in a document
  that changed, came or went, and the keys that read them, directly or
  not: through `&root.key`, or a reference such as `&self.key` at the top
  level. If any key is, so are those that read the whole root, and those
  that copy entries that may read any key, with a spread or a merge.
- **Every other key keeps its value.** A key evaluated again reads them as
  ever, and computes what it reads of them. A context is evaluated again
  only if a key evaluated again can differ in it from the base: if it has
  an operation whose condition holds there, or reads such a key. Elsewhere
  the context keeps its differences from the base, except for those keys.
- **Everything is evaluated again** when a changed document has a
  template, a `..` at its root or a `variant` attribute; when documents
  that did not change come in another order (section 7.1); when a
  reference reads another context (section 8.4); when the layer's
  `schema.crod` changed, or the schema has constraints or sealed fields;
  when an entry seals its target (section 5.4), as values keep no seals;
  with a `variant_keys` rule (section 8.5); and when there is anything to
  report, so that errors are found as they always are.
- **Ids are resolved again, all of them** (section 3.2), not only those in
  the keys evaluated again: what an id names crosses keys, as adding a
  root key `db` changes what `@db` names in a key that neither changed nor
  reads `db`. What resolving finds is found after evaluating and never
  counts as something to report above, so an id that names something
  outside the data does not make every reload evaluate everything.

`Reloaded::evaluated` says how many root keys were evaluated again, or
`None` where everything was. `crol_eval::evaluate_changed` is the same for
compiled layers.

**Other constants.** `CrolData::update_constants` (section 10.7) changes the
constants and evaluates again in the same way: the keys evaluated again are
those with an operation that reads a constant that changed, directly or
through a template, and the keys that read them, by the rules above, in the
contexts where they can differ. A constant set to the value it has changes
nothing. The result, order and fingerprint included, is what composing again
with the new constants gives. A changed constant is no changed document:
`reload` and `update_constants` are independent, and each keeps what the
other gave. `crol_eval::evaluate_changed_constants` is the same for compiled
layers.

---

## 8. Variants

A **variant** is a named alternative of the data, such as an
environment, a region, a platform, a feature or a tenant. Variants can
be combined: the data is evaluated in a **context**, the set of variants
that are active.

### 8.1 Declaring variants

The application declares variants. Data can only add alternatives to a
group the application opens for it.

```rust
pub enum Variant<T = String> {
    Discrete(T),       // a flag: on or off, independent of the rest
    Grouped(Vec<T>),   // alternatives: at most one of them is active
    Open(String),      // a group, named, whose alternatives data declares
}
```

They are declared with `CrolVariants`, passed in `CrolConfig::variants`
(section 10.7):

```rust
let variants = CrolVariants::new()
    .add_grouped(["dev", "prod", "prod_eu"])
    .add_discrete("cache")
    .add_discrete("debug")
    .add_parent("prod_eu", "prod");
```

- Every name is declared once. A name in a selector that is not
  declared is an error.
- **Parents.** `add_parent(child, parent)` gives a variant a parent. A
  variant being active makes its parent active too, and so on up:
  `prod_eu` implies `prod`. A variant and its parent must both be
  `Discrete`, or be in the same group; in a group, an active variant's
  ancestors do not count against "at most one". A cycle among parents is
  an error.
- **Open groups.** `add_open_group("civ")` opens a group, at first
  empty, for alternatives that only the data knows, such as the factions
  of a game that mods add to. A document adds to it with
  `#![variant(civ: empire)]` (section 4.1). Declaring a variant again in
  the same group does nothing; it is an error to name a group that is not
  open, or a variant the application or another group already has. Open
  groups are for variants named by strings, `CrolVariants<String>`.
- If no variants are declared and no group is open, every name the data
  uses in a selector (and that `T` accepts) is a `Discrete` with no
  parent. A `variant` attribute is then an error.

**Typed variants.** `T` is `String` by default. An application may use
its own type instead, so that the variants it passes are checked by the
compiler:

```rust
#[derive(Clone, PartialEq, Eq, crol::VariantName)]
enum Env { Dev, Prod, ProdEu, Cache }

let variants: CrolVariants<Env> = CrolVariants::default()
    .add_grouped([Env::Dev, Env::Prod, Env::ProdEu])
    .add_discrete(Env::Cache)
    .add_parent(Env::ProdEu, Env::Prod);
```

`T` implements `crol::VariantName`, which maps a value to the name data
writes and back:

```rust
pub trait VariantName: Clone + Eq {
    fn name(&self) -> &str;
    fn from_name(name: &str) -> Option<Self>;
}
```

It is implemented for `String` (every identifier is accepted). The
derive (cargo feature `derive`) is for enums without fields; it names
each variant in snake case (`ProdEu` is `prod_eu`), and
`#[crol(rename = "...")]` overrides a name. A selector name that
`from_name` rejects is an unknown variant. (`From<String>` would not do:
the composer needs each value's name to match selectors, and turning an
unknown name into a value must be able to fail.)

A **context** is a set of variants with at most one chosen per group,
together with all their ancestors. The **base** context is the empty
set. `{prod_eu, cache}` is the context in which `prod_eu`, `prod` and
`cache` are active.

**Which contexts are evaluated.** By default, every valid context: each
group's choice (or none) times each `Discrete` on or off. That is 4 × 2 ×
2 = 16 contexts in the first example. `CrolConfig::contexts` lists the contexts
the application uses instead; it is required when the product exceeds
`CrolConfig::max_contexts` (default 4096), unless `CrolConfig::each_variant`
evaluates the base and one context for each variant instead of every
combination, for variants that multiply. A context can also be evaluated
later: `CrolData::evaluate(variants)` adds it to the data without reading
the layers or evaluating the base again, only what the context needs of it,
and it then counts like any other, in the fingerprint as well. Only evaluated contexts are
checked and fingerprinted.

### 8.2 Conditions

On an entry, a variant selector is a **condition**: the entry applies in
every context where the condition holds.

| Condition         | Holds when        |
| ----------------- | ----------------- |
| `<a>`             | `a` is active     |
| `<!a>`            | `a` is not active |
| `<a & b>`         | both hold         |
| `<a \| b>`        | either holds      |
| `<a ^ b>`         | exactly one holds |
| `<(a \| b) & !c>` | parentheses group |
| `<(level >= 1)>`  | the comparison holds in the alternative (section 6.8) |

Precedence, tightest first: `!`, `&`, `^`, `|`, as in Rust. A name is a
variant, or in the body of a resolvable that has it, a boolean parameter;
a parenthesised comparison compares a resolvable's parameters (section 6.8).

`<a + b>` is not a condition but a list: the entries are written once
for each condition, as if under `<a>` and again under `<b>`. It is only
allowed as the outermost operator: `<a + (b & c)>`. The difference with
`|` shows when both hold: `x<a | b>.n: & + 1` adds 1, `x<a + b>.n: & + 1`
adds 2.

**Where conditions are written:**

- `x<c>: e`, `x<c>.p: e`, `-x<c>` and so on. The selector may appear
  anywhere in the target's path: `x.a.b<c>` means the same as
  `x<c>.a.b`; a condition always applies to the whole root key.
- `<c> { entries }`: every entry inside has condition `c`. At the root
  this is a group of root entries; inside a block, its entries are
  fields of that block.
- Inside a block, `field<c>: e` (or `<c> { field: e }`) is a variant
  operation at the block's location: `+web: Service { replicas<prod>: 4, .. }`
  adds `web<prod>.replicas: 4`, ordered after the entry the block is in.
- **Nesting is conjunction:** `<a> { <b> { ... } }`, `x<a>.y<b>` and
  `<a> { x<b>: ... }` all mean `<a & b>`. A `+` list distributes:
  `<a + b> { <c> { ... } }` means `<(a & c) + (b & c)>`.

Variant entries inside blocks are lifted out when the document is read.
They are allowed only in blocks whose location is fixed: blocks that are
an entry's value or the right side of `~` there, and blocks nested in
those as field values. Inside a list, a `??` operand, an arithmetic
operand or a spread, they are an error.

A condition that cannot hold in any valid context (`<dev & prod>`, with
both in one group) is an error.

### 8.3 Evaluating a key in a context

The chain of `x` in context `C` is:

1. all of `x`'s base operations (no condition), as in section 7.2;
2. then every operation with a condition that holds in `C`, ordered by
   **specificity**, lowest first. Operations of equal specificity keep
   the order of section 7.2: layers in load order, and within a layer
   the definition first, then document and source order.

All of them are evaluated in context `C`. So a later layer's change to
the base reaches every context, unless a conditional definition
(`web<prod>: Service { .. }`) replaces the key in that context, which
replaces the base value with every base change in it; and more specific
operations win over less specific ones, wherever they are written.

A key with no operations whose condition holds in `C` is `x`'s base
chain evaluated in `C`. That differs from the base value if `x` references
something that does have such operations, or if `x` has an operation whose
condition holds in the base and not in `C`: `x<!b>` holds in the base, where
no variant is active, and not where `b` is.

**Specificity** of a condition, like CSS selectors:

| Condition         | Specificity                             |
| ----------------- | --------------------------------------- |
| `a`               | 1, plus 1 for each ancestor of `a`      |
| `!a`              | 0                                       |
| `a & b`           | specificity of `a` + specificity of `b` |
| `a \| b`, `a ^ b` | the lower of the two                    |
| a parameter, `(level == 1)` | 1 (section 6.8)               |

With `prod_eu` under `prod`: `prod` is 1, `prod_eu` is 2, `prod & cache`
is 2, `prod_eu & cache` is 3, `prod & !cache` is 1, `prod & (level >= 1)` is
2.

Within one layer, a key may have at most one definition per condition
(conditions compared after normalising order and parentheses);
definitions under different conditions are ordered by specificity like
any other operation.

**Example**, with `prod_eu` under `prod`, and `cache` a `Discrete`:

```rust
+database: Service { host: "db.internal", replicas: 1, .. },
+web: Service {
    replicas: 2,
    database_url: "postgres://" + &root.database.host,
    cache_url: None,
    ..
},

<prod> {
    web.replicas: & * 4,
},
<prod_eu> {
    database.host: "db.eu.internal",
    web.replicas: & + 2,
},
<cache> {
    web.cache_url: Some("redis://cache:6379"),
},
<prod & !cache> {
    web.replicas: & + 1,    // one more web replica when there is no cache
},
```

|                    | base           | `{prod}`       | `{prod_eu}`       | `{prod_eu, cache}` |
| ------------------ | -------------- | -------------- | ----------------- | ------------------ |
| `web.replicas`     | 2              | 9              | 11                | 10                 |
| `web.database_url` | `…db.internal` | `…db.internal` | `…db.eu.internal` | `…db.eu.internal`  |
| `web.cache_url`    | `None`         | `None`         | `None`            | `Some(…)`          |

In `{prod_eu}`: `prod` (1) gives 8, `prod & !cache` (1, later in the
file) gives 9, then `prod_eu` (2) gives 11.

Copying another context's value (`web<prod_eu>: &root.web<prod> ~ {...}`)
is not the same as a parent: the copy is evaluated in `{prod}`, so its
`database_url` would read `prod`'s database.

Applying one key's variant operations to another key is deliberately not
supported: it would make operations into reusable functions. A patch
can be shared as a template instead: `shared_patch := { ... }`, then
`x<b>: & ~ &shared_patch`.

### 8.4 Context in references

Late references inherit the context: while evaluating `web` in
`{prod, cache}`, `..&service_defaults` and `&root.database.port` read
those values in `{prod, cache}`. `&` is early and stays in the chain.

In a reference, a variant selector does not test a condition but
**changes the context** for that reference:

- `&root.db<dev>` makes `dev` active. In a group, it replaces the
  group's current choice: from `{prod_eu, cache}` it gives
  `{dev, cache}`.
- `&root.db<!cache>` makes `cache` (and its descendants) inactive.
- `&root.db<dev & !cache>` makes both changes.

Only names, `!` and `&` are allowed there; `|`, `^`, `+`, comparisons and
parentheses are errors, since they do not name one context. A variant
selector may follow any late reference (`&root.db<dev>`, `&self<dev>`,
a bind); on `&` (early), and on `&default` and a constant (fixed), it is an
error.

### 8.5 Keys only in some contexts

A conditional operation may declare keys the base lacks
(`<dev> { +debug_tools: ... }`) and remove keys (`-cache<dev>`). Whether
that is allowed is the application's rule; `CrolConfig::variant_keys` is
`Any` (default), `NoNewKeys` (every key in a context must exist in the
base), or `SameKeys` (every context has exactly the base's keys).

---

## 9. Grammar

```ebnf
document     ::= attribute* ( entries | block | expr )   (* section 4 *)
attribute    ::= "#" "!" "[" ( use_attr | schema_attr | type_attr | extends_attr | variant_attr ) "]"
use_attr     ::= "use" "(" use_path ( "," use_path )* ","? ")"
schema_attr  ::= "schema" "(" ( module_path | string ) ")"
type_attr    ::= "type" "(" identifier ")"
entry_attr   ::= "#" "[" "type" "(" type_ref ")" "]"   (* section 6.1.2 *)
scope_attr   ::= "#" "[" "scope" "]"                  (* section 6.1.2 *)
type_ref     ::= type_expr ( "." ( identifier | tuple_index | "[" "]" ) )*
extends_attr ::= "extends" "(" module_path ")"
variant_attr ::= "variant" "(" identifier ":" identifier ")"   (* section 4.1 *)
module_path  ::= ( "::" | ( "super" "::" )* ) identifier ( "::" identifier )*   (* section 4.2 *)
use_path     ::= identifier ( "::" identifier )* type_args? ( "as" identifier )?
type_args    ::= "<" type_expr ( "," type_expr )* ","? ">"
type_expr    ::= identifier ( "::" identifier )* type_args?    (* section 6.1.2 *)
               | "[" type_expr ";" integer "]"
               | "(" ( type_expr ( "," type_expr )* ","? )? ")"

block        ::= identifier? "{" entries "}"
entries      ::= ( entry ( separator entry )* ","? )?
separator    ::= "," | line_break                    (* section 5.3 *)
entry        ::= "-" "?"? target
               | scope_attr? bind? ( "+" | "?" | "^" )? target ":" expr
               | value_attrs identifier ":=" expr    (* value bind, 6.1.2 *)
               | variant "{" entries "}"
               | ".." postfix?
target       ::= key "?"? step*
step         ::= selector "?"?          (a "?" not after a variant, and not last)
key          ::= identifier | string | integer | accessor | id
accessor     ::= "[" ( string | "-"? integer | id id_key* ) "]"
id_key       ::= "." identifier | "[" string "]"          (* section 5.1 *)
selector     ::= "." identifier | "." tuple_index | "." id | accessor | variant
variant      ::= "<" condition ( "+" condition )* ">"
condition    ::= cond_xor ( "|" cond_xor )*
cond_xor     ::= cond_and ( "^" cond_and )*
cond_and     ::= cond_not ( "&" cond_not )*
cond_not     ::= "!" cond_not | identifier | "(" condition ")" | comparison
comparison   ::= "(" operand compare_op operand ")"          (* section 6.8 *)
compare_op   ::= "==" | "!=" | "<" | "<=" | ">" | ">="       (* adjacent characters *)
operand      ::= op_product ( ( "+" | "-" ) op_product )*
op_product   ::= op_unary ( ( "*" | "/" | "%" ) op_unary )*
op_unary     ::= "-" op_unary | identifier | literal | constant | "(" operand ")"
tuple_index  ::= decimal digits, no underscore or sign

expr         ::= merge ( "??" merge )*
merge        ::= sum ( ( "~" | "~^" ) sum )*
sum          ::= product ( ( "+" | "-" | "|" ) product )*
product      ::= unary ( ( "*" | "/" | "%" ) unary )*
unary        ::= ( "-" | "!" ) unary | postfix
postfix      ::= primary selector*
primary      ::= literal
               | id
               | reference
               | constant                          (* $name, section 6.1.4 *)
               | resolvable                        (* section 6.8 *)
               | block                             (* Service { ... }, { ... } *)
               | list
               | tuple
               | identifier "(" exprs ")"          (* Some(1), Rgb(1, 2, 3) *)
               | identifier "!" "(" exprs ")"      (* round!(x), section 6.7 *)
               | identifier                        (* None, Red *)
               | "(" expr ")"
resolvable   ::= "\" param ( "," param )* ","? "->" expr
param        ::= identifier ( "in" param_alt ( "|" param_alt )* )?
param_alt    ::= "-"? integer ( ".." "="? "-"? integer )? | string | "true" | "false"
reference    ::= "&" ( identifier | "self" | "top" | "root" | "default" | parents )?
constant     ::= "$" identifier                  (* the name directly after "$" *)
parents      ::= up ( "." "&" up )*
up           ::= "parent" | "super"
bind         ::= identifier "="
value_attrs  ::= ( scope_attr entry_attr? | entry_attr scope_attr? )?
list         ::= "[" exprs "]"
tuple        ::= "(" ")" | "(" expr "," exprs ")"
exprs        ::= ( expr ( "," expr )* ","? )?

id           ::= "@" "::"? ( identifier | string )      (* "::" directly after "@" *)
literal      ::= string | char | integer | float | "true" | "false"
```

Notes:

- `identifier "{"` starts a block, `identifier "("` a named tuple, any
  other identifier is a unit name. `"(" expr ")"` is grouping; with a
  comma it is a tuple.
- `variant` in a selector: after a target or a postfix expression, `<`
  can only start a variant, since comparisons in expressions are macros
  (section 6.7). Inside `<...>`, `&`, `|`, `^`, `!` and `+` are condition
  operators, never references or arithmetic, except inside a comparison's
  parentheses, where `+`, `-`, `*`, `/` and `%` are arithmetic.
- A `(` in a condition starts a `comparison` when a `<`, `>` or `=` is
  inside it at its own level, and a group otherwise.
- `->` is one token. In a `resolvable`, the header's commas separate
  parameters, never entries, and the `expr` after `->` is as long as it can
  be: `\l in 0..2 -> &l + 1` is the resolvable of `&l + 1`.
- `in` is a keyword only in a `param`.
- In a reference, a `variant` may only use names, `!` and `&`
  (section 8.4).
- In `entry`, `"-" target` is removal, and `"-" "?" target` removal if
  set; the `?` directly follows the `-`. An expression never starts an
  entry, so `-1` cannot be confused with it.
- In `selector`, `.0.1` is lexed as `.` `0` `.` `1`, not as the float
  `0.1`, after a `.`.
- `string`, `char`, `integer`, `float` and `tuple_index` are the
  lexical forms of section 2.4.
- In `key`, an `integer` has no sign; a negative key needs the
  `accessor` form (section 5.1).
- A `[` at the start of an entry is an accessor key, never a list.
- An `entry_attr` or `scope_attr` and the entry after it are one entry: a
  line break between them ends nothing.
- In `postfix`, the selectors after an `id` are the id's own keys
  (section 5.1): `@a.b` is one id. Only `.` identifier and an accessor with
  a string are allowed there. The same holds after an `id` that is a
  `key`, or a `selector` after a `.`, up to a `?` or a `variant`; in an
  `accessor` they are the `id_key`s inside the brackets.
- An `@` starts an entry only as its key, with its `:` on the same line;
  anywhere else among entries it is a value out of place.
- `line_break` is no token: it stands where section 5.3 says a line
  break ends an entry. That rule also decides, where `expr` or `target`
  could go on, whether they stop there.

---

## 10. Rust integration

The `crol` crate provides a serde `Deserializer` over evaluated values,
and a `Serializer` that writes plain value documents.

### 10.1 Mapping

| serde request          | Accepts                                                                                                                                                                                                                                                                                       |
| ---------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bool`                 | boolean                                                                                                                                                                                                                                                                                       |
| integers (`i8`…`u128`) | integer within the type's range                                                                                                                                                                                                                                                               |
| `f32`, `f64`           | float or integer (`f32` rounds to nearest)                                                                                                                                                                                                                                                    |
| `char`                 | char                                                                                                                                                                                                                                                                                          |
| `str`, `String`        | string; an id is an error (section 10.5)                                                                                                                                                                                                                                                      |
| `bytes`, `byte_buf`    | list of integers 0–255                                                                                                                                                                                                                                                                        |
| `option`               | `None` → none; `Some(x)` → some(`x`); any other value → some(value) if `implicit_some` (default on)                                                                                                                                                                                           |
| `unit`                 | `()`                                                                                                                                                                                                                                                                                          |
| `unit_struct`          | the struct's name, or `()`                                                                                                                                                                                                                                                                    |
| `newtype_struct`       | `Name(x)` or `x`; a keyed `x` may have the type name `Name` (section 10.2)                                                                                                                                                                                                                    |
| `seq`                  | list                                                                                                                                                                                                                                                                                          |
| `tuple`                | tuple                                                                                                                                                                                                                                                                                         |
| `tuple_struct`         | `Name(a, b)` or `(a, b)`                                                                                                                                                                                                                                                                      |
| `map`                  | keyed value. String keys deserialize into strings, unit enum variants (by name) and newtypes of these; integer keys into integer types; id keys into `crol::Id` and newtypes of it, which take no other key (section 10.5). A type name on it is checked against what wraps it (section 10.2) |
| `struct`               | keyed value whose keys are all strings (section 10.2)                                                                                                                                                                                                                                         |
| `enum`                 | `V`, `V(x)`, `V(a, b)`, `V { ... }` (section 10.4)                                                                                                                                                                                                                                            |
| `identifier`           | field and variant names                                                                                                                                                                                                                                                                       |
| `any`                  | the value's natural form: keyed values as maps (type name dropped), named tuples as single-entry maps from name to payload, ids as their text with `@` (`"@web"`, section 10.5), also as keys                                                                                                 |
| `ignored_any`          | anything                                                                                                                                                                                                                                                                                      |

`crol::IdOr<T>` takes an id, or what `T` takes (section 10.5).

### 10.2 Structs

For `deserialize_struct(name, fields, visitor)` the deserializer checks:

- **Type name.** If the keyed value has one, it must equal `name` (the
  Rust name after `#[serde(rename)]`), the enclosing newtype variant's
  name (section 10.4), or the name of a newtype or transparent struct
  around the struct (below).
- **String keys.** An integer key is an error.
- **Unknown fields.** A key not in `fields` is an error, unless
  `CrolConfig::allow_unknown_fields`.
- **Completeness.** Every field in `fields` must be present, including
  `Option` fields, unless the value has the defaults flag or the field
  is in its defaulted fields (section 10.3). `CrolConfig::require_complete`
  turns this check off, for the types that do not decide it themselves
  (`#[crol(explicit_defaults)]`, section 10.3).
- **Aliases.** A field written by one of its `#[serde(alias)]` names is
  present. serde puts a field's aliases in `fields` without saying which
  field they belong to, so the deserializer groups them from the schema
  given to the composer (`CrolComposer::schema`, section 10.9). Without
  a schema it cannot, and every name in `fields` counts as a field of
  its own. `crol::check` and tools read the aliases from the schema.

Only the final value is checked, so a patch block may leave out
whatever it does not change.

`#[serde(flatten)]` makes serde request a map instead of a struct. This
works, since every keyed value deserializes as a map, but the struct
checks above then do not apply to that struct, except, with a schema, the
one of its type name (below).

**Type names on other keyed values.** A keyed value also becomes a map, a
newtype around one or a `#[serde(transparent)]` struct around one, and a
struct may be inside such wrappers. Its type name, if it has one, must be
one of the names its type has at that place: the names of the newtypes and
transparent structs around it, each the Rust name after `#[serde(rename)]`,
and for a struct its own. In `Name(x)` the newtype is written out, and `x`
is what it wraps, with the names that has. What can be checked depends on
what serde tells the deserializer:

| Rust type                           | serde gives                       | A type name is checked                                               |
| ----------------------------------- | --------------------------------- | -------------------------------------------------------------------- |
| struct, struct variant              | the struct's name                 | always (above)                                                       |
| newtype `struct N(T)`               | `deserialize_newtype_struct("N")` | always: `N`, or a name `T` has                                       |
| `#[serde(transparent)] struct N(T)` | nothing: it forwards to `T`       | with a schema: `N`, or a name `T` has. Without one, as for `T` alone |
| `BTreeMap`, `HashMap`, other maps   | nothing                           | with a schema, where nothing around it names it either: a warning    |

```rust
#[derive(Deserialize, crol::Schema)]
struct NodeScreen(BTreeMap<String, Node>);
```

```rust
dashboard: NodeScreen { +filter: TextInput { placeholder: "Filter" } },
settings: { +filter: TextInput { placeholder: "Search" } },   // the name is optional
dashbaord: Scren { +list: List { vim_keys: true } },   // error: `Scren { ... }` is not a `NodeScreen`
```

- **A newtype** needs no schema. A name that is not the newtype's goes on
  to what it wraps: a struct checks it as its own name, and for a map it is
  the error above. Serde asks for a struct with `#[serde(flatten)]` as a
  map too, so without a schema such a struct inside a newtype takes the
  newtype's name only.
- **With a schema** given to the composer (`CrolComposer::schema`, section
  10.9), the deserializer knows the type at every place of the data it
  loads from that composer (`compose`, `get`, `get_in`, `get_with_ids`,
  `deserialize_root`), counted from the schema's root type as for scopes
  (sections 4.1, 10.5), and compares
  a block's type name with the type there, through `Option`, newtypes and
  transparent structs. This is how the name of a transparent struct is
  checked, and that of a struct with a flattened field. An enum's variants
  name its values, and are checked as section 10.4 says. `crol::check`
  and tools check the same with the schema alone, and report the same
  errors.
- **A map that nothing names**, such as a field `stats: BTreeMap<String,
u32>` written `stats: Stats { ... }`: the name names no type. It loads,
  and with a schema it is a warning, "the type name `Stats` names nothing:
  this is a map, which has no type name", in `CrolData::warnings()`, from
  `crol::check` and in tools. Without a schema nothing tells a map from a
  transparent struct around one, and nothing is said. A later version may
  make this an error.

**A struct at the root.** The root of layered data deserialized as a struct,
with `compose::<T>()` or `deserialize_root`, is a keyed value with no type
name, whose final value is the composed root, and every check above and in
section 10.3 applies to it: an unknown root key, a missing field,
`allow_unknown_fields`, `require_complete`, aliases, `#[serde(flatten)]` and
`#[serde(deny_unknown_fields)]`, which adds nothing to what is checked
without `allow_unknown_fields`, in a block as at the root. `+key`, `?key` and
variants are the operations on root keys of sections 7 and 8, whatever the
schema says: `+name` on a field a lower layer sets is the usual error, and a
`?name` keeps it.

### 10.3 Defaults

Without `..`, a struct must name every field, `Option` fields included.
With `..` (or for a field removed with `-field` or `-?field`), a field
the value does not hold is left out, and serde decides what it becomes:

- an `Option` field becomes `None`;
- a field with `#[serde(default)]`, or in a struct with it, takes that
  default;
- any other field is serde's "missing field" error, to which the
  deserializer adds the span of the value.

So the data says "I am leaving fields out on purpose", and the type says
what they become.

**`explicit_defaults`.** A type can decide for itself whether its fields
take their defaults only with `..`, with `#[crol(explicit_defaults)]`
from `#[derive(crol::Schema)]` (section 10.9):

| On the type                          | Fields left out without `..`      |                                  |
| ------------------------------------ | --------------------------------- | -------------------------------- |
| nothing                              | as `require_complete` says        | an error by default              |
| `#[crol(explicit_defaults)]`         | an error that names them          | whatever `require_complete` says |
| `#[crol(explicit_defaults = false)]` | take their defaults, as with `..` | whatever `require_complete` says |

```rust
#[derive(Deserialize, crol::Schema)]
#[crol(explicit_defaults = false)]
struct Retry {
    limit: u32,
    #[serde(default)]
    backoff_ms: u32,
    jitter: Option<f64>,
}
```

```rust
+a: Retry { limit: 3 },         // backoff_ms 0, jitter None
+b: Retry { limit: 3, .. },     // the same; `..` is allowed and changes nothing
+c: Retry { backoff_ms: 5 },    // error: missing field `limit`
```

With `explicit_defaults = false`, every value of the type is read as if
it had `..`, and the list above applies: a field without a default is
serde's "missing field" error. The setting is about the type, not the
data: it does not set the defaults flag, so it changes no value and no
fingerprint. It says nothing about the types of the fields, which have
settings of their own.

The attribute goes on a struct with named fields, on a struct variant,
or on an enum, for its struct variants that have none of their own. It
is a compile error on anything else, and on what deserializes through
serde's `any` or as a map, where the deserializer cannot ask for `..`:
variants of tagged and untagged enums, and, for
`#[crol(explicit_defaults)]`, a struct with `#[serde(flatten)]`.

**Where `..` counts.** Only the final value is checked (section 10.2),
and the defaults flag is ORed in by spreads and patches (section 5.2).
So for a type that needs `..`, one `..` that reaches the final value is
enough, in any layer or template: a later `web: & ~ { .. }` or a
`..&template` whose template has it. A block that replaces the whole
value starts without the flag.

**At the root.** All of this holds for a struct that is the whole of a
data-mode document (section 4.1), whose block is the composed root. `..` is
written as a root entry, in any layer (section 7.4), and every layer's counts,
since nothing replaces the root:

| On the root struct                   | Fields no layer sets, no root `..` | With a root `..`             |
| ------------------------------------ | ---------------------------------- | ---------------------------- |
| nothing                              | as `require_complete` says         | take their defaults          |
| `#[crol(explicit_defaults)]`         | an error that names them           | take their defaults          |
| `#[crol(explicit_defaults = false)]` | take their defaults                | the same; it changes nothing |

- A field removed with `-key` or `-?key`, and set by no layer above, takes
  its default without `..`, as with `-field`.
- A field with no default is serde's "missing field" error in every row
  that takes defaults, also after `-key`: removing a required field is an error
  of the composed root, not of the layer that removes it.
- `crol eval` shows the filled root: `fill_defaults` writes the defaults the
  schema records, each marked `// default`, and the `..` stays only while a
  field is left out that has no recorded default.

**What can see it.** serde does not pass attributes to a deserializer,
so the setting reaches it through the schema, as aliases do (section
10.2):

- `crol::check`, `crol check`, the language server and `crol eval` read
  it from the schema.
- The loader knows it when given the schema: `CrolComposer::schema`, and
  `crol::from_str_with_schema` for value-mode documents.
- Without a schema (`crol::from_str`, `crol::from_value`, a composer not
  given one) only `require_complete` decides, as for a type without the
  attribute. By default a type with `explicit_defaults = false` then
  fails with the error above, instead of loading something else than
  the tools said; an application that sets the attribute gives the
  loader its schema.

The deserializer finds a type by its serde name and accepted fields. Two
schema types that have both in common cannot be told apart there, and
the setting that asks for the most holds for both (`explicit_defaults`
before `explicit_defaults = false` before nothing).

### 10.4 Enums

`deserialize_enum(name, variants, visitor)` accepts:

| Value                            | Variant | Payload                                                                             |
| -------------------------------- | ------- | ----------------------------------------------------------------------------------- |
| `V`                              | `V`     | unit                                                                                |
| `V(x)`                           | `V`     | newtype `x`, or tuple `(x)`                                                         |
| `V(a, b)`                        | `V`     | tuple                                                                               |
| `V { ... }`                      | `V`     | struct variant, **or** newtype variant whose payload is deserialized from `{ ... }` |
| `V { ... }` as a newtype variant |         | the payload struct's type name check accepts `V`                                    |

The last rule lets a root map of mixed types deserialize into a Rust
enum:

```rust
#[derive(Deserialize)]
enum Definition { Service(Service), Volume(Volume) }
```

```rust
+web: Service { replicas: 2, .. },   // Definition::Service(Service { replicas: 2, .. })
```

Internally tagged, adjacently tagged and untagged enums go through
`deserialize_any`, which loses type names. They work as they would with
`serde_json::Value`, with that restriction. So `#[serde(untagged)] enum
Child { Id(Id), Inline(Node) }` cannot read `Stack { ... }` as a `Node`;
`crol::IdOr<Node>` is the type for a place that takes an id or a value
written in place (section 10.5).

### 10.5 Ids

`crol::Id` holds an id as written: its keys and whether it starts from the
root. It accepts only an id (`@web`), not a string, and a `String` accepts
only a string: `@web` there is an error, "expected a string, found an id;
a field that takes ids is a `crol::Id`".

**As a map key** it is the same: `HashMap<crol::Id, u32>` is written
`{ @web: 1 }`, with any id as a key, a path id or one from the root as
well (section 3.1). A string key there is an error, "expected an id key,
found the string key web; write `@web`", and so is an integer key. Any
other map refuses an id key, "expected a string key, found the id key
`@web`; only a map keyed by `crol::Id` takes id keys", and so does a
struct: a value takes id keys or it does not. The `Id` a key gives is the
id first written for its entry (section 3.1).

```rust
pub struct Id { /* keys, rooted */ }
impl Id {
    pub fn key(name: impl Into<String>) -> Id;   // `@name`
    pub fn path(&self) -> &[String];
    pub fn name(&self) -> Option<&str>;          // the single key of `@web`
    pub fn is_rooted(&self) -> bool;             // `@::web`
}
```

**Ids as text.** Where an id is text, the text is its CROL syntax, `@`
included: `@web`, `@"odd id"`, `@settings.filter`, `@::web`. It is what
`Display` writes and `FromStr` reads, what `Id` serializes to and accepts
in other formats (`"@web"` in JSON), and what an id is through `any`: in
`#[serde(flatten)]`, `#[serde(untagged)]` and `serde_json::Value`. An `Id`
accepts text only if it starts with `@`, so it tells an id from a string
also where serde buffers the value. There a `String` gets the text,
`"@web"`, since serde reads the value before it knows the type. An id key
is the same text through `any`, so a flattened map keyed by `Id` reads its
keys, and one keyed by `String` gets `"@web"`. Ids are
equal when written alike: `@x` and `@::x` are different ids.

**An id or a value.** `crol::IdOr<T>` is a place that takes an id or a
`T` written in place, for data that refers to other data by id and writes
small things where they go:

```rust
pub enum IdOr<T> {
    Id(Id),     // `@name`
    Value(T),   // the value itself
}
```

```crol
children: [
    @filter,                                // IdOr::Id
    Label { text: "q: quit", muted: true }, // IdOr::Value(Node::Label { .. })
],
```

The kind of the value decides: an id is the `Id` side, also when `T`
could take one, and anything else is the `Value` side and must
deserialize as `T`. So `IdOr<String>` takes `@web` and `"web"` and tells
them apart. The `T` is deserialized as a field of type `T` would be:
type names pick enum variants and are checked (section 10.2), `..` and
`explicit_defaults` apply (section 10.3), errors carry the value's place,
and ids inside it are reported with their `rust_path`. The id is an id
like any other: it resolves through the scopes around its place, is
reported as an `IdUse`, and is a warning, or with `strict_ids` an error,
when it names nothing. An id is still no lookup: a path does not go
through one, and a value written in place that is a scope is one.

`IdOr` asks for a newtype struct with a reserved name, `$crol::IdOr`, as
`Id` does with `$crol::Id`. The CROL deserializer recognizes the name and
hands an id over as its text through `visit_newtype_struct`, and anything
else through `visit_some`, with the type names it has. The reserved name
is no type name a value may carry. Every other call reads the plain form:
in it the text of an id, a string that starts with `@`, is the id, and
an error, the one `Id` gives, if it is no id; it is never given to `T`
instead. Anything else is given to `T`, a `Some` of it to a `T` that is
an `Option`. The plain form comes from deserializers that pass themselves
on through `visit_newtype_struct` (serde_json, and serde's buffer under
`#[serde(flatten)]` and `#[serde(untagged)]`), and from those that forward
a newtype struct to `any` and call `visit_str`, `visit_map` and the rest
directly. A deserializer that forwards over an option calls `visit_some`
too; what the `Some` holds then goes to `T` without the `@` check.

Under `flatten` and `untagged` an id is the `Id` side and is reported, as
the deserializer records ids before serde buffers them, and a value is
what the buffer holds, so a `T` works there if it works there alone: a
block that needs its type name does not (section 10.4). A string that
starts with `@` is the id there, and is not reported. Read directly from
CROL, `"@web"` and `"@ hi"` are strings like any other.

`IdOr` is no map key: a value takes id keys or it does not (section 3.1).
The key deserializer and serializer refuse it, "`IdOr` cannot be a map
key; a map takes id keys (`crol::Id`) or it does not". Another format
cannot, and writes such keys as the text they hold. A format that does
not describe itself, such as bincode, can write an `IdOr` and cannot read
one, since nothing in what is written says which side it is.

**Reported uses.** Every id the deserializer produces is recorded as an
`IdUse`, returned beside the value, with what it resolved to (section 3.2),
an id key as well, also in a value document:

```rust
#[non_exhaustive]
pub struct IdUse {
    pub id: Id,
    pub span: Span,                  // where it was written; for a key, its entry's value
    pub rust_path: String,           // web.depends_on[0]; for a key, grenade.bonus[@is_biological]
    pub target: Option<DataPath>,    // where it resolved to; None: nothing
}
let (svc, ids): (Service, Vec<IdUse>) = data.get_with_ids("web")?;
```

A `DataPath` is a place in the data from the root, of steps
`DataStep::Key` (a string, integer or id key), `Index` (of a list) and
`Element` (of a tuple or a named tuple's payload), and is written as a
path: `dashboard.filter`, `screens[0].list`, `grenade.bonus[@armored]`.
`CrolData::contains_path` and `CrolData::type_name_at` look one up. An id
key resolves at the map's place. An id is recorded also where serde
buffers values, since the deserializer records it before.

**What is checked.** After evaluating, the loader resolves every id of
the composed context, in values and in keys. An id value that names
nothing is a warning in `CrolData::warnings()`, since ids may name things
outside the data; `CrolConfig::strict_ids` makes it an error, and a reload
that fails so keeps the last good data. These are found after evaluating
and are not the evaluator's (section 7.9). An id key that names nothing is
the evaluator's error (section 3.2), with or without `strict_ids`. Where
the schema types a field `Id([types])` (section 10.10), `crol::check` also
says when what an id names is of no such type, in every evaluated
context; a map typed `Map(Id([types]), _)` has its keys checked the same
way, and `crol::check` says where a map has a key its type does not take,
as the deserializer would. Value documents (`crol::from_str_with_ids`)
have no schema, so there only `#[scope]` makes scopes, and id values are
reported only through `IdUse`.

**The loader needs the schema** for scopes of `#[crol(scope)]` types:
`CrolComposer::schema(...)`, as for `&default` (section 6.1.3), since the
loader does not read `#![schema]`. Without it, the same data resolves as if
there were none of those scopes, and its id keys are compared so too: the
evaluator has the scope types from the same schema (section 3.2). The loader cannot see this by itself;
`crol check` and the language server, which have the schema, say so at
the first id that resolves only through such a type. They cannot see the
loader either, so the application says in the schema that it loads with
it: `crol::schema::build::<T>().loaded_with_schema()`, written as
`loaded_with_schema: true` in the schema file (section 10.10). Then they
do not say it. A crate that publishes a schema and the loader that uses it
says it once, for everyone whose data names that schema; an application
that loads such data with a loader of its own must then give it the schema
too, since the tools no longer say so.

**For tools,** `crol::IdResolver::new(&root).schema(&schema)` resolves the
ids of evaluated data as the loader does, and `crol::check_ids` reports
them. `.within(&path)` keeps to the ids at a place or in what is there.
`scopes(&id, &location)` returns a `ScopeChain`: what the id names, and
each `IdScope` around it, innermost first, with its place, whether it has
the id's first key, and its `ScopeKind`: `Root`, `Flag` for `#[scope]`,
or `Type` for a `#[crol(scope)]` type, where a value with both is a
`Flag`. `found` is the scope the id resolved in. `chains()` returns this
for every id, as `ids()` finds them; `is_key` and `place()` tell an id
key, which is within its map and its entry. As text, a `ScopeChain` is the line
that `crol explain` prints (section 11).

### 10.6 Errors from deserialization

Evaluated values keep the span and layer of the expression that produced
them, so a deserialization error points at source:
`expected u16, found -1 (local, overrides.crod:3:12, while deserializing
web.port)`.

### 10.7 API sketch

The names below are normative in intent, not in every detail.

```rust
use crol::{CrolComposer, CrolConfig, CrolError, CrolVariants};

fn load(root_path: PathBuf, local: &Path) -> Result<Config, CrolError> {
    let variants = CrolVariants::new()
        .add_grouped(["dev", "prod", "prod_eu"])
        .add_discrete("cache")
        .add_parent("prod_eu", "prod");
    let composer = CrolComposer::with_cfg(CrolConfig {
        variants,
        root_path,             // where `::` module paths start (4.2)
        load_extends: true,    // follow #![extends(...)] (4.1)
        ..Default::default()
    });

    let config: Config = composer
        .schema(crol::schema::build::<Definition>())   // optional; for &default, 10.2, 10.3
        .load("::data::base")?     // by module path
        .load(local)?              // by file system path
        .with_variant("prod_eu")?
        .with_variant("cache")?
        .compose()?;               // evaluate in {prod_eu, cache}, deserialize
    Ok(config)
}
```

**The composer.** `CrolComposer` is a builder, consumed by `compose` or
`compose_data`. Elsewhere this specification calls it, with the
evaluator and deserializer behind it, **the loader**, as opposed to
tools:

- `load(source)` adds a layer on top of those loaded so far (section
  7.1). A `&str` is a module path, a `&Path` or `PathBuf` a file system
  path (relative ones from the working directory). It fails only when the
  source names nothing, cannot be read, or is refused by its extension
  (section 4); syntax and every other error come from `compose`, all
  together. `load_layer(CrolLayer)` adds a layer built in code.
- `with_file_loader(loader)` registers a file loader (below), and
  `without_file_system()` turns off the default one.
- `load_layer_tolerant(layer)` is `load_layer` for tools, which show what
  they can: an `extends` that fails stops nothing, the layer goes on top
  of what the others loaded, and it returns what became of each
  (`ExtendsLoad`: the document, the module path and its range, the layers
  it added, and the error). It takes `&mut self`.
- `with_constant(name, value)` gives the data a constant, which it reads
  as `$name` (section 6.1.4). The value is any `Serialize`, converted as
  `crol::to_value` converts it. It may be called before or after `load`,
  and fails for a name that is not an identifier, a name given twice, a
  value that does not serialize (a float that is not finite among them),
  and a value that does not fit the type the schema declares for the name;
  `compose` checks the last for a schema given after it, and that every
  constant the schema declares is given.
- `with_variant(v)` makes `v` active in the context to compose (section
  8.1). It fails for an undeclared variant (when variants are declared), or a second choice in a group
  that is not an ancestor or descendant of the first. Without any, the
  context is the base.
- `compose::<T>()` evaluates every key in that context and deserializes
  the root as `T` (section 10.4): a struct whose fields are the root
  keys, or a map such as `IndexMap<String, Definition>`. The schema to
  go with it is `build::<T>()` for a struct, whose root type is then the
  whole document, and `build::<Definition>()` or `build::<IndexMap<String,
Definition>>()` for the map, which mean the same (section 4.1). The error
  carries every diagnostic; warnings are dropped (`compose_data` keeps
  them).
- `compose_data()` evaluates every key in every evaluated context
  (section 8.1), as `crol check` does, and returns `CrolData`, for
  reading several values, other contexts, provenance and the fingerprint:

```rust
let data: CrolData = composer.load("::data::base")?.compose_data()?;
for warning in data.warnings() { /* ... */ }

let web: Service = data.get("web")?;                 // in the composed context
let (web, ids): (Service, Vec<IdUse>) = data.get_with_ids("web")?;  // section 10.5
let named = ids[0].target.as_ref().is_some_and(|t| data.contains_path(t));
let ctx = data.context(["prod_eu", "cache"])?;       // checks it is valid and evaluated
let web_eu: Service = data.get_in("web", &ctx)?;
let all: IndexMap<String, Definition> = data.deserialize_root(None)?;  // None: the composed context
let hash: [u8; 32] = data.fingerprint();
let raw: &crol::Value = data.value("web", &ctx).unwrap();
let history = data.explain("web.limits.memory_mb", &ctx); // section 12.3

// Other constants, evaluating again only what reads them (sections 6.1.4, 7.9)
let reloaded: Reloaded = data
    .update_constants()
    .set("foo_count", 43)?
    .remove("debug_level")?          // missing again; an error if the schema declares it
    .apply()?;

// Single documents (value mode)
let config: Config = crol::from_str(text)?;
let config: Config = crol::from_str_with_schema(text, &schema)?;  // 10.3
let config: Config = crol::CrolReader::new()
    .schema(schema)                  // optional, as from_str_with_schema
    .with_constant("home", home_dir)?
    .from_str(text)?;                // also from_str_with_ids
let text: String = crol::to_string_pretty(&config, crol::PrettyConfig::default())?;
```

`CrolData` keeps its constants: `reload`, `evaluate` and `compose_db` use
them, and `update_constants` changes them; `CrolDb::update_constants` does
the same for a database. `update_constants().set` fails as `with_constant`
does, but for a name given before. `crol::from_str`, `from_str_with_schema`
and `from_str_with_ids` are shorthands for `CrolReader`, with no constants:
every `$name` in them is missing.

With typed variants (section 8.1), `CrolComposer<Env>`, `with_variant`,
`CrolData<Env>` and `context` take `Env` values instead of names.
`CrolData` stores values identical to the base value once (shared), so
memory grows with what variants change, not with their number.

**File loaders.** A file loader is where documents come from: it resolves
module paths to sources, and loads sources. Everything the composer reads
by module path, the layers of `load` and the documents of `extends`, goes
through the file loaders.

```rust
pub trait FileLoader: Send + Sync {
    /// The source a module path names; `None` if this loader has nothing
    /// by that name. An error stops the search.
    fn resolve(&self, path: &ModulePath<'_>) -> Result<Option<SourceId>, LoaderError>;
    /// What a source holds.
    fn load(&self, source: &SourceId) -> Result<Loaded, LoaderError>;
}

pub enum Loaded {
    Document(Vec<u8>),                    // UTF-8 text (2.1)
    Directory(Vec<(String, SourceId)>),   // relative path and source of each
}

let config: Config = CrolComposer::new()
    .with_file_loader(Embedded::new())    // asked first
    .load("::data::base")?                // from it, else the file system
    .compose()?;
```

- `FileLoaders::with_file_reader(loader)` keeps the file system's
  resolution, and reads every file it reaches through `loader`'s `load`.
  This is how the language server puts open buffers over the files.
  `FileLoaders::resolve_path(path, root)` is a layer's document by file
  system path, read the same way; like `&Path` given to `load`, it needs no
  name a module path can write, and its relative paths start from its
  directory.
- `ModulePath` gives a loader `segments()`, the names from the root to what
  the path names, with `super` and the directory of the document it is
  written in already applied (section 4.2): `super::defaults` in
  `data/base/web.crod` is `["data", "defaults"]`. A loader cannot be led
  above the root: no segment is empty, `.` or `..`, or holds a `/`, and a
  path that goes above the root is an error before any loader is asked.
  `written()` and `from()` give the path as written and the source of the
  document it is written in, for loaders that want them, and `mode()` what
  is looked for (`Mode::Data` or `Mode::Value`), as a module path has no
  extension (section 4.2).
- Module paths have no scheme, so loaders are chained **by order**: those
  registered, first the first, then the default. The first to give a
  source has the path, and it alone loads that source and what it lists. A
  loader that has nothing falls through to the next; one that fails
  stops the search. A path that no loader has is an error.
- The default is **`FsLoader`**, for `root_path`: the files and directories
  of sections 4.2 and 7.1. Registering `FsLoader::new(dir)` adds another
  tree in front of it. `load` with a `&Path` is always the default's, and
  a relative path written in a document that was loaded that way starts
  from its directory, which only the default knows: other loaders are not
  asked for it, as that document is not at any place in their trees.
- A **`SourceId`** is a source's identity: a name of the loader's choosing
  (`SourceId::new("embedded:data/base.crod")`), which identifies the source
  among those of every loader and so starts with something of the loader's
  own, or a file system path (`SourceId::from_path`), compared by its
  canonical path. Sources are compared by it to load a document once and to
  find cycles of `extends`. It is the document's name in diagnostics and
  provenance (section 12.3), and it is in every error from loading:
  `cannot read embedded:data/base.crod: ...`, and `CrolError::source_id()`.
  Its name is held to section 4 as a file's is, whichever loader gave it:
  one ending in `.crol` cannot be a layer's document, and one ending in
  `.crod` cannot be read as a value document. A name with no recognised extension follows the API that loaded it.
- Documents of a `Directory` are put in the order of section 7.1, whatever
  order the loader lists them in, so its order cannot change the result. Relative paths use `/`; one with an empty, `.` or `..`
  component is an error, and so is listing a directory as a document.
  What a directory holds is up to the loader: section 7.1's rules are
  `FsLoader`'s, except that what it lists is held to section 4.
- A loader must give the same text for the same source for a composition
  to be reproducible (section 7.6). It is `Send + Sync`, as the composer
  is, and blocking.
- **Trust.** A path a loader does not have falls through to the file
  system, also when it is written in a document that loader loaded: a
  document from elsewhere can then `extends` files below `root_path`. For
  documents that are not trusted with those, `without_file_system()`
  takes the default out of the chain, and refuses a `&Path` as well.

`FileLoaders` is the chain itself, `CrolConfig::file_loaders`, for reading
outside a composer: `file_loaders.resolve(module_path, root)` gives a
`ResolvedSource`, whose `load(name)` is a `CrolLayer` and whose `text()` is
the text of a single document. `resolve_value` does the same for a value
document. An application reads a schema or project
file from its loaders this way (`SchemaFile::from_text`, `crol::from_str`),
and loads a project's layers. `with_project_file(path)` names the project
file, the one value document a layer's directory may hold (section 12.4).
`schema::attribute_path` and the functions
that take a `Path` (`SchemaFile::read`, `Project::read`, `Project::find`) are
the file system's, as are schemas named by URL or crate (section 4.1), which
are fetched to a cache and read from there.

`CrolConfig<T>`:

| Field                           | Default                                        | Section |
| ------------------------------- | ---------------------------------------------- | ------- |
| `variants: CrolVariants<T>`     | none declared (any name, as `Discrete`)        | 8.1     |
| `root_path: PathBuf`            | the working directory                          | 4.2     |
| `file_loaders: FileLoaders`     | the file system below `root_path`              | 10.7    |
| `load_extends: bool`            | `false`                                        | 4.1     |
| `contexts: Option<Vec<Vec<T>>>` | `None` (every valid context)                   | 8.1     |
| `each_variant: bool`            | `false`                                        | 8.1     |
| `max_contexts: usize`           | `4096`                                         | 8.1     |
| `variant_keys: VariantKeys`     | `Any`                                          | 8.5     |
| `implicit_some: bool`           | `true`                                         | 10.1    |
| `allow_unknown_fields: bool`    | `false`                                        | 10.2    |
| `require_complete: bool`        | `true`                                         | 10.2    |
| `keep_lowered: bool`            | `true`                                         | 7.8     |
| `init_defaults: bool`           | `false`                                        | 5.1     |
| `strict_ids: bool`              | `false`: an id that names nothing is a warning | 10.5    |

### 10.8 Serializer

`crol::to_string` and `to_string_pretty` write a value-mode document from
any `Serialize` value: structs as `Name { field: ... }` (type names
optional, on by default), maps as `{ key: ... }` with keys written as
section 3.1 shows, `Option` as `Some(x)`/`None` (or bare `x` with
`implicit_some`), floats with section 6.6's formatting, strings with
escapes. Map keys that are not strings, integers, unit variants or ids are
an error. A struct whose serialization leaves fields out with
`skip_serializing_if` gets `..`. serde does not tell the serializer about
`#[serde(skip_serializing)]`, so a struct with such a field reads back
only if it has `explicit_defaults = false` (section 10.3). A `crol::Id` is
written as an id, `@web`, `@settings.filter` or `@::web`, as a map key too:
`{@web: 1}`. A `crol::IdOr` is written as what it holds, the id or the
value with nothing around it, also with type names on; other formats see
the plain form (section 10.5), `"@web"` or the value as `T` writes it, and
read `IdOr::Value("@web")` back as the id. A `crol::Resolvable` is written as
its header and its first alternative, with each other alternative's
differences as entries under the condition that holds there only: a keyed
value as fields of the first, `\level in 0..2 -> { hp: 10, ^hp<(level ==
1)>: 11 }`, and anything else as a field of a block that each alternative
sets, `\level in 0..2 -> { v: 10, ^v<(level == 1)>: 11 }.v` (section 6.8).
Other formats see a map from each key to its value, a tuple key as a list.
The output has no operators other than those;
it is plain data that reads back to the same value, where its id keys name entries of the document it is
read in (section 3.1).

`CrolData::reload(changes)` is for a program watching its files: each
`DocumentChange` gives a layer, a path and the document's new text (`None`
removes it, and a new path adds it). The layers are evaluated again in the
contexts evaluated so far, without reading unchanged documents, and a
`schema.crod` among them counts. Only the keys a change can reach are
evaluated again (section 7.9). `Reloaded::changed` lists the root keys
that were added, changed or removed. If the result does not load, the
error is returned and the data stays as it was.

`crol::DataWriter` writes a data-mode document, for a program that
generates a layer, with values serialized the same way. `declare`, `set`,
`ensure`, `remove`, `template` and `comment` write what they say, and
`variant(condition, |writer| ...)` a variant block, left out if it is empty.
`doc` writes a doc comment (section 2.2) for the next entry.
`patch(key, value)` writes `key: & ~ value`, without any `..` in it,
since a field left out of a patch is not changed. `diff(key, from, to)` writes the
smallest entry that makes `from` into `to`: nothing if they are equal,
else a patch of what differs, at any depth, with `-key` for what is gone,
or a set where `to` cannot be merged into `from`. `finish` formats the
document, and is an error if it does not parse.

A value cannot say what only an expression can, such as `&root.x`.
`crol::Expression::new(text)` holds the text of one expression, without comments,
and is an error for anything else. Serialized, it is written as it is, wherever it
stands in a value; other formats see a string. It is not evaluated, so that
what it means is up to the document it lands in.

### 10.9 Schema

Evaluation and deserialization need no schema, except `&default`
(section 6.1.3), which reads defaults from it, and what serde does not
tell the deserializer: aliases and the type names of transparent structs
(section 10.2), `explicit_defaults`
(section 10.3), constraints and sealed fields (sections 10.12, 10.13). Tools do: a language
server cannot complete field names, show docs or check types without
knowing the Rust types. The schema describes them; it is built from the
Rust types and written to a file.

**Marking types.** `#[derive(crol::Schema)]` (cargo feature `derive`)
marks a type as part of the schema, and allows the `#[crol(...)]`
attributes on it and its fields:

```rust
#[derive(Deserialize, Serialize, crol::Schema)]
#[crol(defaults)]                     // record default values (below)
/// A service that runs one container image.
pub struct Service {
    /// Number of copies to run.
    pub replicas: u32,
    #[crol(refers(Service, Volume))]  // ids must name a Service or a Volume
    pub depends_on: Vec<crol::Id>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub limits: Limits,
}
```

`#[crol(refers(...))]` applies to an `Id` field, the id side of an `IdOr`
field, or to the ids inside a list, option or map of them, and names the
root types an id may name. The value side of an `IdOr` is not affected.
`#[crol(defaults)]` on a type records its default values in the schema,
for `&default` (section 6.1.3) and tools: the struct's
`Default::default()` if it has `#[serde(default)]`, and each field's own
`#[serde(default)]` (`<T as Default>::default()`) or
`#[serde(default = "path")]` (`path()`). The values are serialized, so
the types involved must implement `Serialize`.
`#[crol(explicit_defaults)]` and `#[crol(explicit_defaults = false)]` say
whether fields left out take their defaults only with `..` (section
10.3). It does not depend on `#[crol(defaults)]`: whether a field has a
default is known without recording its value.

`#[crol(scope)]` on a struct with named fields, a newtype or
`#[serde(transparent)]` struct, or a struct variant makes its values scopes
for the ids in them (section 3.2): in a `Screen` marked so, `@filter` names
the screen's own `filter`. A newtype or transparent struct around a map,
`struct Screen(BTreeMap<String, Node>)`, is a scope of the keyed value it is
written as, and needs no `#[serde(flatten)]`, which would read enums in the
map without their names (section 10.1, `any`). On a field, a tuple struct of
several fields, a tuple or unit variant, or a whole enum it is an error. The
schema records it as `scope` (section 10.10), and the loader needs the
schema for it (section 10.5).

**How the schema is built.** The schema comes from the type system, not
from parsing source, so it is complete: the compiler has resolved every
path, alias, generic and macro. `crol::Schema` is a trait, composed like
serde's:

```rust
pub trait Schema {
    fn describe(registry: &mut crol::schema::Registry) -> crol::schema::TypeRef;
}
```

- The derive implements it for a type from its fields and serde
  attributes (`rename`, `rename_all`, `alias`, `default`, `skip`,
  `flatten`, `tag`, `content`, `untagged`, `transparent`,
  `deny_unknown_fields`), with doc comments and the source file and line
  of the type (`file!()`, `line!()`).
- `crol` implements it for the scalars, `String`, `Option`, `Box`, `Rc`,
  `Arc`, `Cow`, std's collections, `IndexMap`, tuples, arrays, `PathBuf`,
  `Duration`, `crol::Id` and `crol::IdOr<T>`. `IndexMap` needs no feature, as `crol`
  depends on `indexmap` anyway. Other crates' types have no
  implementation, so that `crol` needs no dependency on them, nor a
  release for each of theirs.
- A field whose type has no implementation, such as a `chrono` or `glam`
  type, or uses `#[serde(with = "...")]`, takes
  `#[crol(schema = OtherType)]`, naming a type with the same serialized
  shape (`String` for `chrono::NaiveDate`), or `#[crol(schema = any)]`,
  which tools accept without checks. A hand-written `Deserialize` can come
  with a hand-written `Schema`.

**Constants.** The program can declare the constants it gives the data
(section 6.1.4), with their types:

```rust
let schema = crol::schema::build::<Definition>()
    .with_constant::<u32>("foo_count")
    .with_documented_constant::<Limits>("limits", "What each service may use.");
```

The types they use join the schema's. A declared constant must be given
and fit its type, and tools learn the constants from the schema file
without the program running: completion and hover with the type and doc,
and the type of `$name` where it is used (section 12.5).
`crol::check_constant` checks a value against a type, and
`crol::check_constants` checks constants against what a schema declares,
for tools that evaluate with `crol-eval` directly.

**Writing the schema file.** Building the schema runs code, so it is
written by the application, not by `build.rs`. The usual way is a test,
which `cargo test` and CI run anyway:

```rust
#[test]
fn crol_schema() {
    crol::schema::check_file::<Definition>("crol/schema.crol").unwrap();
}
```

`check_file` builds the schema of `Definition` and everything it uses;
`SchemaFile::check_file(path)` does the same for a schema built further, as
with constants (below).
It fails if the file differs, and writes it instead when
`CROL_UPDATE_SCHEMA=1` is set (or the file does not exist). So the file
is never silently out of date in CI. `crol::schema::build::<T>()` returns
the schema as a value, for `CrolComposer::schema` (section 6.1.3) and
`crol::check`. `crol::schema::write::<T>(path)`
writes unconditionally, for an application's own `--export-schema`
flag. The file goes into the crate (`crol/schema.crol`), where tools
find it and from where an application ships it with its data.

**Model.** A `crol::schema::Schema` is plain data: its root type (the
`T` it was built for) and the named types it uses. Section 10.10 gives
its file format. `root` is the path of a named type, so a `T` with no name
of its own, such as a map, is entered in `types` as a transparent type with
an empty `name`, under a path that data never writes
(`Map(String, app::Definition)`). What the root type means in data mode depends
on its kind (section 4.1).

**Names.** Data refers to types by name (`Service { ... }`), and the
deserializer checks names, not paths (section 10.2). Two schema types
with the same name are allowed; a document that uses an ambiguous name
must say which type it means with `#![use(...)]` (section 4.1), and
tools report an ambiguous name without one.

**Checking without the types.** `crol::check(&data, &schema, root, &options)`
(`root`: the path of the root type, or `None` for the schema's;
`options`: a `CheckOptions`, with the `implicit_some`,
`allow_unknown_fields` and `require_complete` of `CrolConfig`) applies the
deserializer's rules (sections 10.1 to 10.5) to evaluated
data using only the schema: to the composed root of each context where the
root type is the whole document, else to each root value (section 4.1). It
checks ids: every id must name a root
key in the same context, whose type is one of the allowed ones. It gives
the same errors, with the same spans, as deserializing would, and is
what the language server and `crol check --schema` use. The conformance
suite runs both on every case to keep them in agreement.

### 10.10 Schema file format

A schema file is a value-mode CROL document, so a `.crol` file, of the type
`crol::schema::Schema`. Its first line names its own schema, so editors
check schema files too (below). An excerpt, for the `Service` of section 10.9
(the definitions of `app::Limits` and `app::Volume` are left out):

```rust
#![schema("crate:crol@1")]

Schema {
    format: 1,
    root: "app::Definition",
    types: {
        "app::Definition": Enum {
            name: "Definition",
            doc: "Everything the data can define.",
            source: ("src/model.rs", 8),
            repr: External,
            variants: {
                Service: { shape: Newtype(Named("app::Service")), .. },
                Volume: { shape: Newtype(Named("app::Volume")), .. },
            },
        },
        "app::Service": Struct {
            name: "Service",
            doc: "A service that runs one container image.",
            source: ("src/model.rs", 15),
            fields: {
                replicas: { ty: U32, doc: "Number of copies to run.", .. },
                depends_on: {
                    ty: List(Id(["app::Service", "app::Volume"])),
                    ..,
                },
                tags: { ty: List(String), default: Value([]), .. },
                limits: {
                    ty: Named("app::Limits"),
                    default: Value(Limits { cpu: 1.0, memory_mb: 512 }),
                    ..,
                },
            },
            ..
        },
    },
}
```

**Top level.** `format` is the schema format's version; tools reject a
schema whose `format` they do not know. `root` is the path of the root
type. `types` maps each named type's path to its definition, in a fixed
order (sorted by path), so the file is stable for version control.
`constants`, written only when the program declares some, maps each
constant's name to `{ ty, doc }`, its type expression and doc (section
6.1.4): `constants: { foo_count: { ty: U32, .. }, limits: { ty:
Named("app::Limits"), doc: "..." } }`. Like `explicit_defaults`, it
changed no `format` (below). `loaded_with_schema: true`, written only when
the program says so (`.loaded_with_schema()`), says that the application
loads the data with this schema, so tools do not warn that it needs it for
`#[crol(scope)]` types (section 10.5). It changed no `format` either.

**Paths** are the Rust module path followed by the type's name as data
writes it (`app::net::Config`, section 4.1). A generic type used with
arguments gets one entry per instantiation, with the arguments as type
expressions: `"app::Pair<U32, String>"`.

**Type definitions.** Every definition has `name` (the serde name),
`doc` (the doc comment, empty if none), `source` (file, relative to the
Cargo workspace root as `file!()` gives it, and line) and:

| Definition    | Rust                     | Extra fields                                                                                                                                                                                                                                                                              |
| ------------- | ------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Struct`      | struct with named fields | `fields`, `deny_unknown_fields` (default `false`), `default` (the struct's recorded default value, if any), `explicit_defaults` (`Some(true)` or `Some(false)` with the attribute of that value, section 10.3; default `None`), `scope` (`#[crol(scope)]`, section 10.9; default `false`) |
| `TupleStruct` | `struct P(A, B)`         | `fields`: list of type expressions                                                                                                                                                                                                                                                        |
| `Newtype`     | `struct N(A)`            | `inner`, `scope` (as for a `Struct`); data writes `N(x)` or `x`                                                                                                                                                                                                                           |
| `Transparent` | `#[serde(transparent)]`  | `inner`, `scope` (as for a `Struct`); data writes only `x`                                                                                                                                                                                                                                |
| `UnitStruct`  | `struct U;`              |                                                                                                                                                                                                                                                                                           |
| `Enum`        | enum                     | `repr`, `variants`                                                                                                                                                                                                                                                                        |

`repr` is `External` (serde's default), `Internal { tag }`,
`Adjacent { tag, content }` or `Untagged`. `variants` maps each variant's
serde name to `{ shape, doc, aliases, explicit_defaults, scope }`, where
`shape` is `Unit`, `Newtype(ty)`, `Tuple([ty, ...])` or
`Struct({ fields })`, and `explicit_defaults` is as for a `Struct`, for
a struct variant, whether its attribute is on the variant or the enum.
`scope` is as for a `Struct`, for a struct variant with the attribute.

**Fields** map each field's serde name to:

| Field     | Meaning                                                                                                                                                        | Default    |
| --------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- |
| `ty`      | its type expression                                                                                                                                            | (required) |
| `doc`     | doc comment                                                                                                                                                    | `""`       |
| `aliases` | serde aliases                                                                                                                                                  | `[]`       |
| `default` | `Required` (no default: must be written, even with `..`), `Unrecorded` (has a default, value not recorded), or `Value(v)` (the default value, written as CROL) | `Required` |
| `flatten` | `#[serde(flatten)]`                                                                                                                                            | `false`    |

`Option` fields without a `#[serde(default)]` have
`default: Value(None)`: serde makes them `None` when absent, so with
`..` they may be left out. Every field of a struct with
`#[serde(default)]` has a default: its own, else `Unrecorded`, with its
value in the struct's `default` if that is recorded. Without `..`,
CROL's completeness rule (section 10.2) requires every field, whatever
its default, unless `explicit_defaults` says otherwise (section 10.3).

**Type expressions:**

| Expression                                 | Rust                                                                                                                                                                                                                    |
| ------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Bool`, `Char`, `String`, `Unit`           | `bool`, `char`, `String`/`str`/`PathBuf`, `()`                                                                                                                                                                          |
| `I8` … `I128`, `U8` … `U128`, `F32`, `F64` | the numeric types; integer ranges follow from the type                                                                                                                                                                  |
| `Bytes`                                    | `serde_bytes` and the like                                                                                                                                                                                              |
| `Id(["path", ...])`                        | `crol::Id`, with the types what it names may have (`Id([])`: any)                                                                                                                                                       |
| `IdOr(["path", ...], ty)`                  | `crol::IdOr<T>`: an id, checked as `Id([...])` is, or a value written in place, checked as `ty` is. What walks data by type sees through it for a value that is no id: type names, defaults, scopes, constraints, paths |
| `Resolvable(key, ty)`                      | `crol::Resolvable<K, T>`: a resolvable (section 6.8), its parameters' values checked as `key` is (a tuple of a type for each parameter, where there are several), and each alternative as `ty` is. What walks data by type sees through it to each alternative |
| `Option(ty)`                               | `Option<T>`                                                                                                                                                                                                             |
| `List(ty)`, `Set(ty)`                      | `Vec`, `VecDeque`, slices; `HashSet`, `BTreeSet` (elements unique)                                                                                                                                                      |
| `Array(ty, n)`                             | `[T; n]` (a tuple of `n` in serde)                                                                                                                                                                                      |
| `Tuple([ty, ...])`                         | tuples                                                                                                                                                                                                                  |
| `Map(key, value)`                          | `HashMap`, `BTreeMap`, `IndexMap`; with `Id([...])` as the key, a map that takes id keys, whose keys are checked as ids are                                                                                             |
| `Named("path")`                            | a type in `types`                                                                                                                                                                                                       |
| `Any`                                      | anything; not checked                                                                                                                                                                                                   |

`Box`, `Rc`, `Arc`, `Cow` and other wrappers that serde makes
transparent are left out: `Box<Service>` is `Named("app::Service")`.

The generated file writes only the fields that differ from their
defaults and ends those blocks with `..`, so it stays readable.

**A file's own schema.** A `.crol` document whose `#![schema("...")]` names
`crate:crol`, with no version, with the requirement this version of crol writes
or with this version, is a schema file. Nothing else makes one: not its name,
nor that a project's `schema` names it. The schema of schema files is built into
crol, as `crol::schema::build::<SchemaFile>()`, so `crol check` and the language
server use it directly, with or without the features for remote schemas, and
with no lookup, cache or network, like the project file's (section 12.4). It
describes a schema file at every level, with docs: `Schema`, `TypeDef`, `Repr`,
`VariantDef`, `VariantShape`, `Field`, `FieldDefault` and `TypeExpr`, and takes
what is written in `default` as `Any`. It is
what `crate:crol` resolves to, also for another requirement that this version
meets, in which case it goes through the cache, where it replaces what an
earlier build of the same version left.

**Compatibility.** A field added with a default that leaves the meaning
of existing files as it was does not change `format`: `explicit_defaults`
is such a field. A file that does not use it is the same as before, and
a tool that does not know it rejects the files that do, as an unknown
field, instead of checking them by other rules. A type expression added
so is such an addition too: `IdOr(...)` and `Resolvable(...)` did not change
`format`, and a tool that does not know them rejects the files that use them,
as a whole.

### 10.11 Views and queries

Deserializing a root key gives a whole value in one context. A program
that wants a few fields of many values, or how a value differs across
contexts, reads the evaluated data through these instead:

- **`CrolData::distinct(key)`** gives the distinct values of a root key
  across the evaluated contexts, each a `Variation` with the contexts it
  has that value in. Values are compared as in section 3.3. The order does
  not depend on the order contexts were evaluated in: contexts by their
  names, the base first, and values by their first context.
- **`View`** is a type that reads fields by path.
  `#[derive(crol::View)]` implements it for a struct with named fields:
  a field reads the value's field of its own name, as serde names it, or
  `#[crol(path = "combat.range.max")]`, through `Some(...)`. The attribute
  means the same to `#[derive(crol::Navigable)]` (section 10.14), and other
  `crol` attributes mean nothing to a view. Where a path
  is missing, the field takes the default the schema records for it from
  the value's type name (section 6.1.3). Failing that an `Option` is
  `None`, `#[crol(default)]` takes the field type's `Default`, and
  anything else is an error. `CrolData::variations::<V>(key)` is
  `distinct` with each value read into `V`.
- **`CrolData::query()`** chooses root keys in one context, the base
  unless `in_context` names another: `of_type(name)` by type name, and
  `holding(path, value)` by a value at a field path, or a list that holds
  it. An id counts as its text there. `holding_at(path, value)` does this
  at a typed path (section 10.14) that starts at the type of the values, and
  can go through a list or an `Option`. `keys()` and `views::<V>()` give the
  result in the order of the keys, compared byte by byte, so it is the
  same on every machine.

A query only reads evaluated data. Data cannot select keys by what they
hold, since what a patch selects would depend on what patches do.

### 10.12 Constraints

A **constraint** says what a field's value must be, beyond its type.
The Rust model names constraints, and says what they are or leaves that to
the data:

```rust
#[derive(crol::Schema)]
#[crol(constraints(positive = Min(0)))]        // defined by the program
#[crol(open_constraints(channel = OneOf(["voice", "music"])))]
struct Unit {
    #[crol(constraint = "positive")]
    hp: i32,
    #[crol(constraint = "channel")]
    channels: Vec<String>,
    #[crol(key_constraint = "stat")]           // defined by the data
    bonuses: BTreeMap<String, i32>,
}

#[derive(crol::Schema)]
#[crol(constraint = "percentage")]             // wherever the type is used
struct Percent(i32);
```

`constraint` on a field applies to its value, and on an `Option`, a list,
a set, an array or a map to what it holds. `key_constraint` applies to a
map's keys. On a newtype or transparent struct, `constraint` applies
wherever the type is used. The constraints are:

| Constraint              | Holds for                                                                                                       |
| ----------------------- | --------------------------------------------------------------------------------------------------------------- |
| `Min(n)`, `Max(n)`      | a number not below, or not above, `n`                                                                           |
| `Range(a, b)`           | a number from `a` to `b`, inclusive                                                                             |
| `OneOf([...])`          | one of these values; a string, an id and a unit name count as their text                                        |
| `Refers(["Type", ...])` | an id, or a string, naming a root value of one of these types; `#[crol(constraints(x = Refers(Type)))]` in Rust |

The schema file records the name on the field or type, and the program's
definitions in `constraints`. A definition from
`#[crol(constraints(...))]` is **sealed**: the program relies on it, and
no layer may change it. One from `#[crol(open_constraints(...))]` is open.

**`schema.crod`.** A document with this name at the root of a layer is not
data. It patches the constraints, and a schema is generated, so a
definition cannot be written there. A document of that name deeper in a
layer is ordinary data.

```rust
// data/base/schema.crod
constraints: {
    stat: OneOf(["hit_points", "speed"]),
    percentage: Range(0, 100),
}

// mods/my_mod/schema.crod
constraints.stat: OneOf(& + ["armour"])
```

These documents are data-mode documents, evaluated in layer order on top
of the program's definitions, with these differences:

- `constraints` is the only root key, and a block at it merges with the
  layers below instead of replacing them;
- there are no variants;
- what a layer defines is open.

A program applies them with `SchemaFile::patched(sources, layers)`.
`CrolComposer`, `crol` and the language server do this themselves.
Changing a sealed constraint is an error, and so are a constraint nothing
defines and, for a composer, a `schema.crod` without a schema.

Constraints are checked on the final value, in every evaluated context, and
an error points at where the value was written. They need the schema, as
`explicit_defaults` does (section 10.3); they change no value and no
fingerprint.

### 10.13 Sealed fields

`#[crol(sealed)]` on a field means that only the layer that defines a value
can set that field. On a type, it seals all of its fields, wherever it
is used.

```rust
#[derive(crol::Schema)]
struct Tech {
    #[crol(sealed)]
    original: Option<Original>,
    name: String,
}
```

The layer that **defines** a root key is the lowest layer with an operation
on it. All of that layer's operations may set the field, conditional
ones too, so a later layer can still define a new value and set it there.

The check compares values, not operations. For each context, the field's
final value must equal its value in the layers up to the defining one,
evaluated alone. So it does not matter how a field changes: a path, a
higher layer's definition, a removal, or a late reference to something a
higher layer changed. Setting it to the value it has is no change. The error
is on the operation above the defining layer that leads to the field, else
the first on that key, else the key's definition. A defining layer that
does not evaluate alone has nothing to compare with, and is not checked.
This costs one more evaluation for each such layer below the top one, and
only for a schema with sealed fields.

The schema records the mark on the field, and a `schema.crod` cannot
change it. Sealing changes no value and no fingerprint. For a seal written
in the data, `!field: value`, see section 5.4.

### 10.14 Databases and transactions

A `CrolDb` reads layered data through typed paths, and changes it by writing
operations to one layer, the **active layer**. A change is an ordinary
operation (section 5): the layers below stay as they are written, late
references follow it, and `explain` shows it.

```rust
let mut db = CrolComposer::<Variant>::with_cfg(config)
    .load("base")?
    .load_active("user.crod")?
    .compose_db::<Config>()?;

let a = Config::path().options().a();

let name = db.select()
    .with_variant(Variant::Prod)?
    .get(Config::path().items().at(1).name())?;

let mut tx = db.transaction()
    .with_variant(Variant::Prod)?
    .at(Config::path().retries()).set_expr(croxp! { & + 2 })?
    .at(&a).set_expr(croxp! { !& })?
    .within(Config::path().options(), |o| o
        .at(Options::path().port()).update(|p| p + 1)?
        .at(Options::path().limits().cpu()).set(2))?;

let retries = tx.get(Config::path().retries())?;
tx.at(Config::path().max_retries()).set(retries)?.commit()?;

db.save()?;
```

**Paths.** `#[derive(crol::Navigable)]` gives a type `T::path()`, which starts
a path at `T`, and a method for each field that continues it. A path is a plain
value that does not borrow the database, so it can be kept and used again. It
is typed by where it starts and by the type it ends at, and it stands for a
target's selectors (section 5.1):

| Step                | On                                 | Selector                                                    |
| ------------------- | ---------------------------------- | ----------------------------------------------------------- |
| `.field()`          | a struct, as serde names the field | `.field`                                                    |
| `.at(i)`            | a list                             | `[i]`                                                       |
| `.key(k)`           | a map                              | `.k` or `["k"]`, as section 3.1 writes it                   |
| `.t0()`, `.t1()`, … | a tuple                            | `.0`, `.1`, …                                               |
| `.some()`           | an `Option`                        | `?` on the step before it where the path goes on, else none |

A step can be taken whatever the data holds. A path that is missing is an error
where it is used, and that includes a field left out for its default. A write
through `.some()` goes through a `None`, as `?` does (section 5.1). A field whose
type has no `Navigable` needs `#[crol(leaf)]`, and a path ends there. The derive
makes any type but a struct with named fields, enums included, one that paths
end at.

`at(i)` is positional. A saved write goes to index `i`, whatever element is
there by then.

**Reading.** `db.select()` takes `&self`. `with_variant` chooses the context, as
it does on the composer (section 10.7), the base if it is not called, and
`get(path)` deserializes the value at the path. The context must be evaluated:
`db.evaluate(variants)` does that.

`view::<V>(path)` reads a `View` (section 10.11) of the value at the path, which
must be set and at or below a root key. Inside that value the view's rules
apply, so a field it lacks can take a default where `get` is an error. `query()`
is a `Query` in that context, and if it was not evaluated, reading the query is an
error.

**Transactions.** `db.transaction()` takes `&mut self`, and runs its operations
in sequence. `with_variant` chooses the transaction's context, and is an error
after its first operation. Every step that can fail returns a `Result`.

- `at(path)` moves to a path, and cannot fail: it records a place. What follows
  it is one of `set`, `set_expr`, `update` and `remove`, which returns the
  transaction.
- `set(value)` writes `^target: value`, so a block never merges (section 5.1).
- `set_expr(expression)` writes `target: expression`.
- `update(closure)` gives the closure the value at that point of the transaction,
  and writes what it returns as `set` does.
- `remove()` writes `-target`.
- `get(path)` reads the value at that point of the transaction, and leaves it
  open. `view::<V>(path)` reads a view the same way.
- `query()` is a `Query` in the transaction's context, at that point of it, and
  leaves it open. In a scope it still covers every root key.
- `within(path, closure)` gives the closure a transaction whose paths start at
  `path`, and goes on from there when it returns. Scopes nest, and share the
  context and the operations of the transaction they are in.
- `commit()` applies the operations, and returns `Reloaded` (section 10.8), with
  no change if there were none.

The value at a point of the transaction includes its earlier operations.
`get`, `view`, `query` and `update` evaluate if an operation is pending, and that
takes about as long as a reload. `set`, `set_expr` and `remove` never evaluate. An error from
`update` ends the transaction, and one from `get`, `view` or `query` leaves it open.

`commit` evaluates what is still pending and runs every check that loading runs,
constraints and sealed fields included. If it fails, the data stays as it was,
as for `reload`. Dropping a transaction without `commit` discards it.

**Where a write applies.** A transaction in the base context writes base
operations. Any other writes under the condition that names its whole context:
`<prod_eu & cache>` for `{prod_eu, cache}`. Nothing that holds in a context is
more specific than that condition (section 8.3), and the active layer is the
last, so the write holds in that context. It reaches other contexts only as
any operation under that condition does: not `{prod}`, and `{prod_eu, cache, x}`
unless something more specific applies there.

A base write reaches every context, except where a more specific operation
applies. That is not an error: `web.port: 5` under `<prod> { web.port: & * 4 }`
reads 5 in the base and 20 in `{prod}`.

`commit` still checks that each write took effect in the transaction's context,
which a condition that holds in the base, such as `<!cache>`, can prevent. After
`set` or `update`, the value at the path must equal what was written (section
3.3), unless a later operation of the transaction changed it. After `set_expr`,
the operation must be in the value's history (section 12.3), with nothing after
it that does not use the value below. Otherwise `commit` is an error naming the
operation that won.

**Expressions stay relative.** `set_expr` stores the operation, not its result.
`& + 2` means two more than the layers below say, every time the data is loaded:
if the base goes from 1 to 10, the value goes from 3 to 12. `set` is for a fixed
value. An expression means what it means written at that target in the active
layer. `update` always stores a constant, so on a computed value it ends the
computing. Where the language can say it, `set_expr` is preferred: it follows
the data, and it needs no evaluation.

**`croxp!`.** `crol::croxp! { ... }` is an `Expression` (section 10.8), parsed
when the program is compiled, so that a mistake in it is a compile error. Types
are not known then, so nothing checks the result against the path's type before
it is read. `#name` puts a Rust variable in the expression, as a value serialized
as in section 10.8 (`croxp! { & + #delta }`). The macro is then a `Result` of an
`Expression`, which `set_expr` also takes, and reports if serializing failed. `#` means nothing else in an expression. The macro keeps the adjacency
rules of section 2.5, by the positions of the tokens.

**The active layer.** `load_active(file)` names one `.crod` file, is
the last layer, and can be used once: a `load` after it is an error, and so
is any other kind of file, or a directory. A document that does not exist is an empty
layer, so a program's first run needs nothing else.

The database owns this document, and writes all of it (a non-goal of section 0
rules out editing around what people wrote). It holds only what a transaction
writes, in order, under variant blocks: `^target: value`, `target: expression`
and `-target`. Anything else in it is an error on loading, and comments are not
kept.

It holds a list of operations for each condition, in the order they were
made. An operation that uses the value below is added to the list. One that does
not, and a remove, also takes out the operations under that condition at its
target and below it, since they can no longer matter, and so that a root key
is never defined twice in the layer (section 7.2). A remove of something the
layers below do not set takes those out and is not written.

**Saving.** `commit` changes the data in memory, and `db.save()` writes the
committed operations to the active layer's document, through a temporary file
in the same directory and a rename. If the document's text is not what was last
read or saved, `save` is an error and writes nothing. Without an active layer,
transactions work and `save` is an error. `db.save_as(source)` writes a new
document, an error if it exists, which becomes the active layer's. The next run
has to load it.

### 10.15 Resolvables

`crol::Resolvable<K, T>` holds a resolvable (section 6.8): a `T` for every
alternative of its parameters.

```rust
#[derive(Deserialize, crol::Schema)]
pub struct Defs { units: HashMap<String, crol::Resolvable<(u32, bool), Unit>> }

let unit: &Unit = defs.units["artillery"].resolve((1, true)).unwrap();
```

- **`K`** is the parameter's type, or a tuple of them in header order where
  there are several: an integer type, `bool`, `String`, or an enum of unit
  variants that deserializes from the names a header writes. Each value of
  the domain is deserialized as `K` once.
- **Reading.** `resolve(key)` is the alternative's value, and `None` outside
  the domain; `get(&key)` borrows the key. `iter()` gives each key and value in
  domain order, `keys()` the domain, `values()` the distinct values, `params()`
  the parameters' names and `domain(name)` one parameter's values. Resolving is
  a lookup: every alternative was evaluated with the data.
- **Deserializing** checks that every value of the domain fits `K` and that
  every alternative deserializes as `T`; an error names the alternative,
  `expected u32, found -1 (..., while deserializing units.artillery (level = 2,
  elite = true).hit_points)`. Identical alternatives are deserialized and
  stored once. A plain value where a `Resolvable` is expected is an error,
  "expected a resolvable (`\params -> value`)". `Resolvable` asks for a newtype
  struct with a reserved name, `$crol::Resolvable`, which the CROL deserializer
  and serializer recognize.
- **Other formats** see a map from each key to its value, a tuple key as a
  list (section 10.8), and read one back. A `Resolvable` read from one has no
  parameter names, so the CROL serializer cannot write it, an error that says
  so.
- **Made in Rust.** `Resolvable::from_fn(params, f)` makes one of the
  parameters' names and values, each alternative's value given by `f` of its
  key; `map(f)` changes the values.
- **The schema** records `Resolvable(K, T)` (section 10.10), and tools check a
  header against `K`: as many types as parameters, and every value fitting its
  type.

---

## 11. Command-line tool

`crol` (crate `crol-cli`):

| Command                                                | Does                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| ------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `crol check [<layer>...]`                              | read and evaluate the layers (each `name=source` or a source, named after it, where a source is a module path (section 4.2) or a file system path, the module path if both name something; without any, those of the project file, of each of its layer stacks in turn, section 12.4), or one or more value documents (below), each on its own; check them against the schema if one is given or configured; print diagnostics; exit 1 on errors             |
| `crol eval [<layer>...] [--context a,b] [key[.path]]`  | print evaluated data as a plain data-mode document (or one value); with a schema, struct fields that take their defaults are written out with the defaults the schema records, each marked `// default` (`--no-defaults` leaves them as the data does)                                                                                                                                                                                                       |
| `crol eval [<layer>...] --all-contexts`                | print the base data, then for every other evaluated context a block `<a & b & !c & ...> { ... }` whose condition holds in that context only, with the keys whose value differs (`key: value`) or that are missing (`-key`). A `..` at the root is written in the base, or in the block of a context that has it where the base does not; for a root struct, a removed field as `key: (), -key`. The output is valid CROL and evaluates back to the same data |
| `crol explain [<layer>...] [--context a,b] key[.path]` | print the operations that produced a value (section 12.3), and for each id in it the scope it resolved in (below)                                                                                                                                                                                                                                                                                                                                            |
| `crol compile <layer> [-o <file>]`                     | write a layer as a `.crob` file (section 7.8), by default beside it                                                                                                                                                                                                                                                                                                                                                                                          |
| `crol fmt [--check] <file>...`                         | format `.crod` and `.crol` files in place (or check). Formatting does not depend on the mode (section 12.2). It takes files, so a directory is an error                                                                                                                                                                                                                                                                                                      |
| `crol fingerprint [<layer>...]`                        | print the fingerprint in hex                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| `crol from-ron <file>`                                 | convert a RON value file to a CROL value document, on standard output, to keep in a `.crol` file                                                                                                                                                                                                                                                                                                                                                             |
| `crol --init`, `crol init`                             | set up the Cargo project around the working directory for CROL (below)                                                                                                                                                                                                                                                                                                                                                                                       |
| `crol lsp`                                             | run the language server on standard input and output (section 12.5)                                                                                                                                                                                                                                                                                                                                                                                          |

Common flags: `--discrete a,b`, `--group a,b,c` (repeatable), `--open civ` (repeatable), `--parent child=parent`, `--color auto|always|never`,
`--message-format human|json`, `--project <file>`, `--stack <name>`,
`--schema <file>`, `--offline` (section 4.1).
`check`, `eval`, `explain` and `fingerprint` also take `--const
name=<value>`, repeatable: a constant (section 6.1.4), its value read as a
CROL value (`--const foo_count=42`, `--const 'home="/home/me"'`), over the
`constants` of the stack in use (section 12.4). A constant used without a value is
as in section 6.1.4: missing, or an error if the schema declares it.
Without layer arguments, every command that needs layers reads them, with
the variants and options, from the project file.

**Stacks.** A command works out the layer stack of what it reads from the
project (section 12.4), and that stack gives the layers, schema, root and
options. `--stack` names one, and reads the project file even with layer
arguments. `crol check` without layers checks every stack, one after the
other. A `.crol` file is checked in the stack whose `files` match it; with
`--stack`, only that stack's are tried. Every other command that evaluates
layers needs one stack: the project's only one; else, with layer arguments
and `--project`, the one whose layer directories hold them; else it stops
with an error that lists the stacks, as `cargo run` does with several
binaries, and so it does for layer arguments of different stacks.

**Errors.** `check`, `eval` and `fingerprint` treat every error alike, in
data and in value documents, whether it comes from reading, evaluating or
the schema: they print the diagnostics, exit 1, and print no data and no
fingerprint, since neither would be fit to use. With `--message-format
json`, standard output then holds the diagnostics only. Warnings change
none of this. `explain` shows how a value came about, which may be how to
find a mistake, so it does not check the schema.

**Ids in `explain`.** Nothing evaluates through an id, so the operations
do not say what one names; what is worth seeing is the scope it resolved
in, since shadowing is intended (section 3.2). Where the value at the path
is an id or holds ids, `explain` prints `ids:` after the operations, and
a line for each id in the data of the context, in the order of the data:
the place of the id (for an id key, that of its entry, `bonus[@armored]`,
though it resolves at its map's), then

```text
the id `@filter` names `dashboard.filter`; scopes: `dashboard` (`#[crol(scope)]`, has `filter`), the root (has `filter`, shadowed)
```

- First what it names, as a path of the data (section 10.5), or that it
  names nothing; for a path id that stops at a key, at which.
- Then the scopes around it, innermost first, ending at the root. Each
  says what makes it a scope, `#[scope]` or `#[crol(scope)]` (the flag,
  for a value with both, since that needs no schema), and whether it has
  the id's first key: `has`, or `no`. The first that has it is the one
  the id resolved in. Those after it that have it too say `shadowed`.
- An id from the root, `@::x`, asks the root only, so the other scopes say
  `passed by ::`.

The schema is read for its `#[crol(scope)]` types and for nothing else.
A value without ids has no such lines. `crol::IdResolver::scopes` returns
the same as a `crol::ScopeChain`, whose text is the line (section 10.5).

**Layers and keys.** `eval` and `explain` take a key after the layers, so
their last argument is told apart by its form alone, never by what exists
on disk, and a command means the same wherever it is run. It is a key if
it has the form of a key with its path (section 5.1: `web`, `web.port`,
`web.tags[0]`, `web["a b"]`) and does not end in `.crod` or `.crol`.
Anything else, such as `data::base`, `./base`, `data/base`,
`a.crod` or `base=data/base`, is a layer. Every argument before the last is
a layer. So:

- `crol eval web.port` in a project prints that value of the project's
  data, and `crol eval data/base web.port` that value of the layer.
- A bare name in the last place is a key. A layer there is written
  `./base` or `::base`; `crol check` and `crol fingerprint` take no key,
  and read `base` as a layer.
- A key `x` with a field `crod` is written `x["crod"]`.
- The key of `explain` is required: a last argument that is not a key is
  an error. A key with no layers before it and no project file is an
  error that says how to name a layer.

**Modes.** Commands choose the mode by the rules of section 4:

- With one source that is a `.crol` file, `check`, `eval` and `fingerprint`
  read it in value mode. It is checked against `--schema`, else, for a
  file called `project.crol` or given with `--project`, the schema `crol`
  provides, else its `#![schema(...)]`, else the type the `files` of the
  project found, or given with `--project`, give it (section 12.4). `eval` prints the
  value, with a key and path the value there; with a schema, defaults are
  written out as above. `fingerprint` is over the value (appendix B).
  `--context`, `--all-contexts` and the flags that declare variants are
  errors, as a value document has no variants. A stack's schema and
  root type are for its layers: a value document only gets them through
  its `files`.
- `check` also takes several `.crol` files and nothing else, and checks
  each as above, on its own, in its own stack.
- `explain` follows a value through layers, so a `.crol` file is an error
  that points to `crol eval`.
- A `.crol` file among other sources (but for `check`, among other `.crol`
  files), or written `name=source`, is a layer, and an error.
- Anything else is a layer, data mode. Module paths on the command line are
  layers too: a value document is given by its file.

`crol --init` looks for `Cargo.toml` in the working directory, then in
the directories above it; the nearest is the Cargo project. Next to it,
it writes a commented, formatted project file `project.crol` (section
12.4) with one layer, `base`, in `data::base`, and creates that directory
with a document `main.crod` holding only comments, unless that file exists, so
that every command works at once and the layer survives version control.
It then prints what is left to do; it changes no manifest or source
file. It is an error, exit 1, with nothing written, when there is no
`Cargo.toml`, when `project.crol` exists there (it is never overwritten),
or when `data/base.crod` exists (the module path would be ambiguous,
section 4.2). `--init` takes no command.

---

## 12. Tooling support

### 12.1 Syntax tree

The parser produces a **lossless concrete syntax tree**: every byte of
the input, including whitespace, comments and invalid text, is in the
tree, and printing the tree gives the input back. The parser recovers
from errors (a missing separator, an unclosed brace) and keeps parsing, so an
editor gets a tree and all syntax errors for a half-written file. A
typed AST layer gives access to entries, targets and expressions over the
tree.

### 12.2 Formatter

`crol fmt` is idempotent and keeps comments. Style:

- 4-space indentation; a maximum line width of 80 (configurable);
- a block, list or tuple goes on one line if it fits and has no
  comments, else one entry per line with a trailing comma. A block
  written with a line break directly after its `{` stays broken, so
  authors can keep a short block on several lines; lists and tuples
  always reflow;
- top-level entries go one per line with no comma after them; so do the
  entries of a document's outer braces, since these are removed. Nested
  blocks, variant blocks at the top level and a typed outer block count
  as nested, and keep their commas; a variant block's own `}` at the top
  level has none. A comma stays where a line break would not separate
  two entries (section 5.3): before a top-level `-12` or `-[key]`, and
  before an entry that starts with `+`, `-`, `<` or `[` and is kept as
  written because of a comment inside it;
- a binary operator stays at the end of the line it follows, and never
  starts one, so wrapping cannot split an entry in two. A binary expression
  that does not fit fills each line up to an operator, and goes on one level
  further in; a block, list or tuple after an operator stays there and
  breaks inside instead;
- a named tuple or macro call whose only argument is a block, list or tuple
  breaks inside that argument, so `List([` and `])` each share a line, unless
  the argument is empty or a comment stands beside it;
- a `#![use(...)]` goes on one line if it fits, else one path per line with
  a trailing comma;
- a `#[type(...)]` goes on its own line above its value bind, written with
  no spaces in its steps and a space after each `,` and `;` of a type
  (`#[type(HashMap<String, [i32; 3]>)]`, `#[type(Foo.collections.[].[])]`);
- spaces around binary operators and after `:` and `,`; none inside
  `&name`, `@id`, selectors or `..&x`; binds have a space before and
  after `=` and `:=`;
- blank lines between entries are kept, but at most one;
- a `..` marker is moved to the end of its block, and duplicates are
  removed;
- the outer braces of a document written as one untyped block are removed;
- string keys that are identifiers are written bare, and `["name"]` in a
  path as `.name` (section 3.1). An id key is written as it is, brackets
  included, since `[@a].b` and `@a.b` are different paths (section 5.1).

Nothing here depends on the mode, which is why `crol fmt` needs no more
than the file: in both modes such braces mean nothing, and a typed block is
kept (it is an error only when a data-mode file is read).

Where these rules leave a choice open, the formatter follows rustfmt's
style.

### 12.3 Provenance

For any evaluated path and context, `CrolData::explain` returns the list of
operations that contributed to it, in order, with span, layer, entry
kind and the value after each step. This answers "why is this value
what it is?" in the CLI, and lets the language server show the evaluated
value and its history on hover. A path takes an alternative of a resolvable
on it (section 6.8), written as the condition that holds there only:
`crol explain 'artillery<(level == 1) & (elite == true)>.name'` gives the
operations of that alternative, the conditional ones on its parameters
among them. Without one, the value of a resolvable is not at a path inside
it, and the steps show none. For the language server, the library
API must also provide:

- incremental re-evaluation is not required; re-evaluating everything
  after an edit must be fast enough for interactive use (target: 10 000
  root keys and 16 contexts in under 200 ms);
- spans map back to files and positions;
- the definition of a key or bind, and every reference and id use of it, can be
  found from the chains (go to definition, find references).

### 12.4 Project file

Tools that are not the application, the CLI and the language server,
learn the layers, variants and options from a **project file**,
`project.crol`, found by searching from the current directory (or
the editor's workspace folder) upwards. It is a value-mode CROL document
of the type `Project`, whose schema `crol` itself provides. The project file
in use is never read as data, even when it lies inside a layer's
directory, and is the one `.crol` file that is no error there; any other
`.crol` file in a layer's directory is, also one named `project.crol`.
`--project` takes any name but one that states another mode.

```rust
Project {
    layers: List([
        { name: "base", dir: "data::base", read_only: true },
        { name: "extension", dir: "data::extension", .. },
        { name: "local", dir: "data::local", .. },
    ]),
    variants: [Grouped(["dev", "prod", "prod_eu"]), Discrete("cache")],
    parents: { prod_eu: "prod" },
    constants: { foo_count: 42, home: "/home/me" },  // stand-ins (below)
    options: { implicit_some: true, allow_unknown_fields: false, .. },
    schema: Some("crol::schema"),
    root: Some("app::Definition"),     // the root type (section 4.1)
    files: [                           // value-mode documents and their types
        { glob: "config::*", type: "app::Config" },
    ],
    ..                                 // `stacks`, below
}
```

- `dir` is a module path (section 4.2), written as a string; the root
  directory is the project file's. The language server resolves it through
  a file loader (section 10.7) that puts open buffers over the file
  system. `read_only` layers
  (generated data, vendored data) are loaded but get no diagnostics or
  code actions in the editor.
- `constants` gives the constants the program gives at run time (section
  6.1.4) stand-in values, with which the CLI and the language server
  evaluate the data. They belong to a stack, as its schema does, since the
  stacks are different programs' data: each stack's are checked against what
  its schema declares, and a `.crol` file reads those of the stack whose
  `files` match it. Names are identifiers. `--const` overrides them (section
  11).
- `layers` is either `List([...])` or `Command(["my-app", "list-layers"])`.
  A command prints the layer list as a CROL value, for
  applications whose load order is itself data (extensions enabled by
  the user, for instance). It runs in the project file's directory, once
  at start and again when the language server is asked to reload.
- `schema` takes the same forms as the `schema` attribute (section 4.1),
  a module path written as a string:
  the file the application wrote (section 10.9), a URL, or a crate. An
  application that ships its data also ships this file, so people
  editing the data without the source get the same checks. Without a
  schema, tools check syntax, evaluation and ids' existence, but not
  types.
- `root` is the path of the root type of the layers' data: a struct for the
  whole document, or an enum of the application's definition kinds (section
  10.4) for each root value. The rule of section 4.1 goes by the type it names.
  It defaults to the schema's root type. It says nothing about `.crol` files,
  which `files` gives a type. Type names in `root` and `files` are schema paths;
  a plain name is accepted when it is unambiguous.
- `files` gives value-mode documents a type: it is how a `.crol` file
  outside the layers opts in to the project's schema. A document that
  matches is checked as a value of that type, against `schema`, with the
  project's `options`, in the language server, and in `crol check`, `crol
eval` and `crol fingerprint` given that one file. It is an error if the
  project has no `schema`, or the schema has no such type.
- Which schema a `.crol` file gets, first what applies: `--schema` (CLI);
  for the project file, the one `crol` provides; its `#![schema(...)]`, by
  that schema's rules, whatever the globs say (section 4.1); the first glob
  in `files` that matches it; nothing, for syntax and evaluation checks
  only, with no project schema or root type. A `.crod` file in no layer is
  a layer of its own in the editor, with its own `#![schema(...)]` or else
  that of what it extends, never `files`.

**Globs.** A `glob` is written like a module path (section 4.2): segments
separated by `::`, from the project file's directory, so a leading `::`
changes nothing. It says which files match; it is not resolved, and
nothing lists a directory for it, so the result depends on a file's path
alone, never on what else exists.

- The last segment is matched against the file's name without `.crol`.
  Every other segment is matched against one directory, in order, except
  `**`, which matches any number of directories, also none.
- In a segment, `*` matches any part of one name, also none, and every
  other character matches itself, by Unicode scalar value: `config::*`,
  `config::app_*`, `config::**::*`. Case counts, on every platform.
- A segment holds letters, digits, `_` and `*`. `**` is a whole segment
  and not the last, `super` is not allowed, and no segment is empty. A glob
  that breaks this is an error in the project file.
- Only `.crol` files match, by the name of the file, canonical, below the
  canonical project directory: one outside it never matches, also through
  a symbolic link. No name in the path may be hidden (start with `.`). A name
  that is no identifier does match: `config::*` matches `config/my-app.crol`,
  which a module path could not name.
- Entries are tried in the order written, and the first that matches
  decides.

**Layer stacks.** A project can hold data of unrelated kinds, built from
different Rust types, such as theme definitions and UI definitions. Each
kind is a **layer stack**, with its own layers, schema, root, options and
`files`, checked and composed on its own, as a project with one stack is.
`stacks` maps names to stacks, in the order written:

```rust
Project {
    stacks: {
        theme: {
            layers: List([
                { name: "base", dir: "themes::base", read_only: true },
                { name: "user", dir: "themes::user", .. },
            ]),
            schema: Some("crol::theme_schema"),
            files: [
                { glob: "config::theme_*", type: "Theme" },
            ],
            ..
        },
        ui: {
            layers: List([{ name: "base", dir: "ui", .. }]),
            schema: Some("crate:fleet-ui@2#ui"),
            files: [
                { glob: "config::screens::**::*", type: "Screen" },
            ],
            ..
        },
    },
    ..
}
```

- A stack has `layers` (required), `options`, `schema`, `root`, `files` and
  `constants`, each as above. A project written with these at the top has one stack,
  `default`, and `crol::project::Project::read` puts it in `stacks` under
  that name. A project with `stacks` has none of them at the top, nor
  `options` other than the defaults: that is an error, and so is a project
  with neither `layers` nor `stacks`. `variants` and `parents` are the
  project's, for every stack. A stack's name is an identifier.
- A schema belongs to a whole stack, never to one layer: with a struct
  root, the layers of a stack are checked together as one value.
- **Every file belongs to one stack.** A stack owns the `.crod` files in its
  layer directories and the `.crol` files its globs match. A file that two
  stacks could claim is an error in the project file, reported at both
  globs or both layer directories, so which stack a file belongs to never
  depends on the order. Globs are compared by their form, as they match:
  two overlap when some path matches both. Layer directories overlap when
  one is the other or above it, by their module paths; those a layer
  command prints are not compared. Within one stack, globs may overlap, and
  the first that matches decides, as above.
- **A stack extends only its own files.** An `#![extends(...)]` in a
  document of a stack's layers that names a file or directory in another
  stack's layer directories is an error at its module path, in `crol
check` and the editor. Extending a file of no stack, or of the same
  stack, works as in section 4.1. The file extended is still checked in
  its own stack, with its own diagnostics.
- **Ids stay in their stack.** An id names a root key of its own stack only
  (section 10.5). A stack that needs a value of another's has its own type
  for it; the checker never loads a second schema to resolve an id, and
  `#[crol(refers(...))]` stays within one schema.
- A `.crod` file outside every stack's layer directories is not part of
  the project; in the editor it is a layer of its own, as above.
- Section 11 says which stack each command uses. The language server works
  out the stack of the file being edited, and its schema, root, options and
  ids are that stack's. `--schema` and a document's `#![schema(...)]` work
  with a stack's schema as with a project's (above, section 4.1): a `.crol`
  file goes by its own attribute before `files`, and a document in a
  stack's layers whose attribute disagrees with the stack's schema gets a
  warning.
- An application builds one composer per stack and gives each its schema;
  each stack's schema is generated by a `crol::schema::check_file::<T>(...)`
  test of its own (section 10.9).

### 12.5 Language server

The language server (`crol lsp`, library crate `crol-lsp`) gives an
editor what the loader knows, while typing. It speaks LSP over standard
input and output, through `lsp-server` and `lsp-types`, and is
editor-neutral; section 12.7 is the Zed client, and 12.8 the Helix one.

**Workspace.** The extension gives a document's mode, in a project or
not (section 4). Without a project file, it serves each open document on
its own: syntax, evaluation (a `.crol` file as a value-mode document, a
`.crod` file as a layer on its own, on top of its
`#![extends(...)]` layers, loaded by the composer as for `crol check`,
with open buffers over the files), and checks against its
`#![schema(...)]` if it has one, else the one the nearest extended
document names. A project file (section 12.4) and a schema file (section
10.10) have the schema built into crol. Hover, go to definition, completion
and inlay hints see those layers. An open document with another extension
is value mode, as a text with no layers. With a project file, an open
document in none of its layers is served in the same way. At start it reads the
project file, loads every layer and
the schema, and evaluates every context, keeping the provenance
(section 12.3). Open buffers replace their files on disk, saved or not.
After an edit it parses the edited file again at once (for syntax errors
and the outline), and re-evaluates everything after a pause in typing
(default 150 ms), cancelling an evaluation that a newer edit makes stale.
Requests are answered from the latest finished evaluation, so the
editor never waits for one. While a document does not evaluate, as is
normal in the middle of an edit, hover, completion and the values
accepting a field fills in come from the latest evaluation that had a value:
of the project's layers for a file in them, else of that document on its own,
for as long as it stays open. A value on hover says so. Changes to files on disk, the project file
and the schema file are watched: a client that can register watchers is
asked for every `.crod` and `.crol` file in the workspace, and any
change, also to an open buffer, evaluates everything again, so a document
follows what it extends. Files outside the workspace are read again at
each evaluation.

A layer of a project may `extends` too, as in `crol check`. What that
brings in that is no layer of the project goes below the layer, gets no
diagnostics of its own unless it is open, and has a warning on the
`extends` (section 4.1).

**Diagnostics.** Everything `crol check` reports, on the spot: syntax,
reading and evaluation errors, schema errors on final values (unknown
fields, wrong kinds, missing fields, type names), ids that name nothing
or the wrong type, id keys that name nothing (an error, section 3.1),
and warnings. An error that occurs only in some
contexts says in which (`in {prod_eu, cache}: ...`), listing at most a
few and a count. Fields left out of a patch block or path entry are never an error, since
only final values are checked. For the same reason a document of a layered
project with a struct as its root type has no error for the fields other layers
set: fields missing from the composed root are reported on the start of the top
document (section 4.1), or of the top writable one, since a read-only layer gets
no diagnostics. Diagnostics are published for all files
of writable layers, not only open ones, and every diagnostic that has
secondary spans (cycles, two definitions) links to them as related
information. A problem with the project as a whole is put on the file to
blame, else on the project file.

**Constants.** The server evaluates each stack with its stand-in values
(section 12.4). A `$name` with none is missing, so `??` takes its default as
it would in the program; where nothing catches it, it is a warning on the use,
and the values that depend on it fail quietly (section 7.7), so that one
missing value does not flood the file. With a schema that declares constants, a `$name` it does
not declare is a warning: "constant `x` is not in the schema; it is missing
unless the program gives it". After `$`, completion offers the schema's
constants and the stack's stand-ins; hover on `$name` shows its declared type and
doc and its stand-in value.

**A layer that does not load** stops nothing, unlike in `crol check`, for
which it is an error. The problem is put on the file to blame, else on the
project file, and what can be evaluated still is:

- A `.crol` file in a layer's directory is left out, and has the error.
  The rest of the layer loads. A `.crol` file is not data, so everything
  else is as it would be without it.
- A layer that cannot be loaded at all (its `dir` names nothing, or both a
  file and a directory, or a file in it is not UTF-8) adds nothing: its
  files are not evaluated as part of the project, so an open one is served
  on its own, its keys have no values, and hover and completion do not
  offer them. The layers after it are evaluated without it. So are those
  on top of an `extends` that cannot be followed.
- What is missing may be why a layer above it fails, so errors in those
  layers (a patch to a key the missing layer defines, say) are warnings
  that say so until it loads, and the real errors reappear then.
- While the layers do not evaluate this way, hover and completion use the
  latest evaluation that had a value (below), else that of the layers below
  what is missing.

A field's doc, in hover and completion, ends with its constraints and whether
it is sealed (sections 10.12, 10.13), and completion leaves a sealed field out
in a layer above one that has the value's key.

**Hover.** Hover says what a place is for: the doc comment first, then the
type on a line of its own, in Markdown, with nothing to scroll past. Where the
type is a struct, or an `Option` of one, the type is followed by the struct as
Rust writes it, with the type of each field (a flattened field under
`#[serde(flatten)]`), in a `rust` code block; the struct's own name is in it,
so on its own it replaces the line. Past 20 fields the rest are `/* … */`.
Evaluated values are for inlay hints, `crol eval` and `crol explain`.

On a key, a value, a reference or an id, the doc comments written in data (section
2.2) come before the field's: those of every operation on that path in the
chain of the context in use, lowest layer first. A patch's note adds to the
definition's, and a reference or an id shows the docs of what it names. A value
document has no layers: there they are those of the entry at that path in its
root.

- On a target or key, for the segment under the cursor (`limits` in
  `web.limits.cpu: 2` is `web.limits`): the field's doc comment and type.
- On a value: the same doc as on the key of its entry. That goes for the
  value's first token (a literal, a name, the bracket it opens with), the `:`
  before it, and everything it holds that is in no field of its own: the
  elements of a list or tuple, the values of a map, and what `Some(...)` and
  other payloads hold, at any depth. The type is that of the value there.
- On the name of a built-in macro or its `!` (section 6.7): how a call is
  written, with its parameters, and what it does, and nothing of the field
  around it. A name that is no macro is a value like any other.
- On an enum variant's name, as a value or the name of a block or payload: the
  variant's doc, else the field's, and the type as `Enum::Variant`. On a type
  name: the field's doc, else the type's. The document as a whole is in no
  field, and has the doc of its type, and so does a root entry where the root
  type is that of each root value. Where it is the whole document (section
  4.1), a root entry is a field like any other.
- A field with no doc shows its type alone. Where the schema knows nothing, as
  without one or in what `Any` holds, and on what is no key or value, as a bind's
  name or a document attribute, there is no hover.
- On a `#[type(...)]`, for the segment or step under the cursor: the type there,
  as Rust writes it, and its doc. On a value bind's name and on `&name`, with a
  type: the type, as for a value.
- On a reference or id, after those: what it names, and its value if that fits
  on a line, since that cannot be read off the document as a written value can.
  An id written in a template names something in each place the template is
  spread into (section 3.2): each is shown. An id key names what it resolves
  to at the value it is a key of, whichever id the data has its entry under.
  Other paths have no step for an id key, so hover says nothing of the
  values in an entry with one. On an id, then the line that
  `crol explain` has for it (section 11): what it names, or that it names
  nothing, and the scopes around it, with what makes each a scope and which
  has the key. In a template, a line for each place that says something else.
- In data, on a key or value that more than one operation has touched, in the
  context chosen with the `context` setting: below a rule, each operation with
  its value, file, line and layer. One operation adds nothing to the document.

**Inlay hints** (optional, off by default): the result after an
expression that computes something (`& * 4` shows `= 2048`), the value of
an entry or an element of a list, tuple or `Name(...)`, in the
context chosen with the `context` setting.

**Completion.** The type expected at the cursor is found from the
root, one bracket at a time, at any depth. The root of a value document, and of
a data document whose root type is the whole document (section 4.1), is a value
of the root type; in other data a root value is. That is decided in one place,
and everything below follows from it, at the top of a document as in a block:
through struct fields, map
values, list and tuple elements, `Some(...)` and other payloads, struct
variants, `Type { ... }` values, dotted targets and variant blocks. An
enum in a dotted target or an unnamed block is taken as the variant of
the value there. This uses the tokens before the cursor, so an
unfinished line, at the cursor or above it, changes nothing. Nothing is
offered in strings and comments. Every item replaces the word at the
cursor, except in such a string (below). `:`, space, `{`, `[`, `(` and `,`
trigger completion, as do `.`, `&`, `<` and `@`.

- Keys: in a block of a known type and after a `.` in a target, the
  fields not written yet (in that block, not one around a variant
  block), with those of flattened fields, each with its doc. At the top of a
  data document with a struct root, those are the root's fields not written in
  that document; a field set by a lower layer is still offered, as a field of
  a patch is, with the value below to fill in. A block of a
  tagged or untagged enum (section 10.4) has no name to say the variant, so
  it offers the tag and the fields of every variant, and an adjacently tagged
  one its tag and content. Accepting
  one fills in the value below if there is one
  (typing `rep` in a patch of `web` gives `replicas: 2`), else a
  placeholder of the right shape; only the name before an existing `:`.
- Values: after `key:`, in a list and in a payload, enum variants and
  type names that fit the type there;
  `true`/`false`; after `@`, the keys of the scopes around the cursor,
  innermost first (section 3.2), filtered by `#[crol(refers(...))]`;
  `None`/`Some`. After `@` where a key goes, the same for the scopes around
  the value the key is of. A `crol::IdOr` place offers both: after `@`
  the keys its `refers` allows, and otherwise the values of the type
  written in place, whose fields and paths are offered as that type's.
  In a schema file (section 10.10), `root` and `Named(...)` offer the paths in
  its `types`, as a string or inside the quotes of one, the only place in a
  string where anything is offered.
- After `&root.`, `&top.`, `&self.`, `&parent.`, `&super.` and binds:
  the keys of the evaluated value at that path. After `&` (and `..&`):
  bind and template names, `self`, `parent`, `super`, `top`, `root`,
  `default`.
- In `<...>`: variant names, and in conditions `!`.
- In `#[type(...)]` (section 6.1.2): the Rust names and schema type names;
  after a `.`, the steps the type there has: its fields, tuple indices and
  `[]`.
- After `#[` where an entry starts (section 6.1.2): `scope`, before an entry
  that sets a value, a value bind, or nothing yet, and `type`, before a value
  bind or nothing yet, and not in a variant block. After `#![` (section 4.1):
  `use`, `schema`, and for the document's mode `type`, or `extends` and
  `variant`; only before the first entry or expression, and `type` only for a
  document that can have one. Each has its doc, and neither list has an
  attribute that would be an error there, such as one the entry or document
  already has and takes once. The closing `]` need not be written yet.
- After `..&root.`: root keys whose value is keyed.
- Hover on a template use shows the template and where it is defined;
  go to definition jumps there.

**Navigation.**

- Go to definition: on a root key, its definition entry in the nearest
  layer below or at the cursor (with every layer's as alternatives); on
  a bind, the bound entry; on an id, the definition of what it names
  where its value ends up, which for an id in a template is one in each
  place it is spread into; on an id key, of what it names at the value it
  is a key of; on a
  reference path, the entry that set the final value there.
- "Go to value below": the operation that produced `&` at the cursor,
  through go to definition on a bare `&`.
- Find references: for a root key, every operation on it in every
  layer, every reference to it, and every id that resolves to it; for a
  key inside a root value, or an id, every id that resolves to that
  place, id keys as the data has them; for a bind, its uses.
- Document symbols (the outline): root entries with their entry kind
  and type name (`+web: Service`, `<prod> › web.replicas`), nested
  blocks as children. Workspace symbols: every root key.

**Code actions.**

- Write the values below as comments, for one entry: the fields of the
  value below that the entry does not set, inserted as `// field: value`
  lines.
- Add the missing fields of a struct, filled from the value below or
  with placeholders; or add `..`. For a root struct, at the end of the
  document the diagnostic is on.
- Quick fixes from diagnostics: a misspelt field or id (by edit
  distance), `+x` on a key that is set to a patch, `&name` without a bind
  to `&self.name`.

Nothing is written to a file unless the user accepts an action.

**Rename.** Of a bind, within its scope: its declaration and every use,
and for a template those in every document.

Of a key, at any depth: from the key in a target, from a reference whose
path goes through it, or from an id that names it. In a path, the key
under the cursor is the one renamed: on `filter` in `@settings.filter`
that is `settings.filter`, on `settings` it is `settings`. A key is a
place in the evaluated data, and what names it is found by what resolves
to that place, not by its text. The rename changes:

- the key in the target of every operation on the place, in every layer
  and every context: definitions, patches, removals, and path entries
  that go through it;
- the step that names it in every reference whose path can be read off
  the document: `&root`, `&self`, `&parent`, `&top`, `&` and entry
  binds, with their selectors;
- the key that names it in every id that resolves to the place, where
  the id's value ends up in the data of any context (section 3.2). In a
  path id only that key changes: renaming `settings.filter` to `query`
  makes `@settings.filter` `@settings.query`, and renaming `settings` to
  `prefs` makes it `@prefs.filter`. A `@filter` that names another key,
  as one in another scope does, stays.

A new name that is not an identifier is written as a string (section
3.1): `"odd id"` as a key, `@"odd id"` as an id, and `["odd id"]` where
it follows a `.`. It may be given as a string literal, which is how the
editor shows such a key.

The rename is refused, changes nothing, and says what is in the way,
when:

- an id that names the key is written once and names another key
  elsewhere, as an id in a template that is spread into two scopes does.
  Its text cannot change for one and stay for the other. The message
  names the id and the other keys;
- it would change what an id names. An id that is renamed would find the
  new name in a nearer scope, which shadows the renamed key; or an id
  that is not renamed, and names a key of the new name further out, or
  nothing, would find the renamed key first. The message names the id
  and what it would name;
- the keyed value has a key of the new name already, in any context;
- the key is not written at its own place: it is written in a template,
  or comes in through a spread or a reference, where renaming it would
  rename it in every value that gets it. A key written under an id key
  is not followed either, since what the id names decides its place;
- the key is an id itself, `@x` in `@x: v` (section 3.1), or an id key
  names it: renaming those is left for later;
- a document to change is in a read-only layer, or has changed since the
  last evaluation, or the data does not evaluate.

Last, the server evaluates the documents as the rename would leave them,
and refuses unless every context's data is what it was, but for the key
and the ids that name it. What it cannot follow, as a reference through a
computed value (`(& ~ &other).port`), is so refused rather than broken.
The schema is not asked: a field's key is renamed in data when the Rust
type changes too.

An id that no context's data holds, as one that a higher layer replaces,
is not found, and stays as it is.

**Formatting** of a whole document, through the formatter (section
12.2). **Semantic
tokens** tell apart what the grammar alone cannot: keys, type names and
enum variants (from the schema), early and late references, binds, and
operations that are definitions or patches.

**Settings** (initialisation options, changeable at run time):
`context` (the context for inlay hints and the layers on hover; default the
base), `inlay_hints`, `debounce_ms`, `remote_schemas` (section 4.1)
and `project` (a project file path, overriding the search).

**Application-specific checks.** Checks the format cannot do belong to
the application (section 0). An application may build its own server
binary from the `crol-lsp` library, passing a function that receives the
evaluated `CrolData` and returns diagnostics with spans; they are published
with the others. `crol lsp` is that library with no extra checks.

### 12.6 Tree-sitter grammar

`tree-sitter-crol` is a tree-sitter grammar of section 9, for editors'
highlighting, folding, indentation and structural selection, which work
without the language server and before a project file exists. It
is registered for `.crod` and `.crol` files, and has one grammar for both,
as the parser does, since the modes differ in what a document may mean and
not in its syntax. It accepts exactly what the Rust parser accepts: the conformance suite's
syntax cases are run through both, and CI fails when one accepts what
the other rejects. Its external scanner applies section 5.3, with a
hidden zero-width token for a line break that ends an entry. Its node names follow the AST's (`entry`, `target`,
`block`, `reference`, `bind`, `condition`, ...). Queries for
highlights, brackets, indents, outline, folds and text objects are
kept with the grammar, so every editor can use them.

### 12.7 Zed extension

The Zed extension lives in `editors/zed/`:

- `extension.toml`: id `crol`, the grammar (`tree-sitter-crol` from
  `https://github.com/DreamLogics/crol`, pinned to a commit; moved to a
  repository of its own if Zed's grammar loading needs one), and the language server for the language `CROL`.
- `languages/crol/config.toml`: the language (`.crod` and `.crol` files, `//` line
  comments and `/* */` block comments, brackets `{}`, `[]`, `()`, `<>`
  for conditions, auto-closing quotes), and the queries from 12.6:
  `highlights.scm`, `brackets.scm`, `indents.scm`, `outline.scm` (used
  until the server runs), `textobjects.scm`.
- `src/lib.rs`, compiled to WebAssembly: the extension's
  `language_server_command`. It uses, in order: the `binary.path` from
  the user's Zed settings for the `crol` server; a `crol` on the
  `PATH` of the worktree; a release binary for the platform, downloaded
  from the latest GitHub release of `DreamLogics/crol` and cached by
  the extension. It passes the
  `initialization_options` and `settings` from Zed's settings through
  (section 12.5).

The extension is first installed as a dev extension from the repository,
and published to Zed's extension registry once the grammar and server
are stable. Clients for other editors (VS Code, Neovim) need only
small configurations, which can follow later.

### 12.8 Helix configuration

Helix has no extensions, so `editors/helix/` holds what a user adds to
their own configuration:

- `languages.toml`: the language (as in 12.7, with `project.crol` marking
  the root), the `crol lsp` server, and the grammar from 12.6, pinned to a
  commit. The server's settings (section 12.5) are its `config`.
- `queries/crol/`: `highlights.scm`, `indents.scm`, `textobjects.scm` and
  `rainbows.scm`. Helix has its own names for captures and its own model of
  indentation, so these are not the queries from 12.6, but written for the same
  grammar. CI checks that they compile against it.

---

## 13. Errors at a glance

**Syntax**: invalid token, unterminated string or comment, a missing
comma or line break between entries, a missing comma before `-12` or
`-[key]` after a remove or a variant block, or between elements,
unbalanced brackets, a file that is not UTF-8, `...`, a space
after `&`, `@` or `$`, `1u8`, `1.`, a constant as a key, in an accessor or
in a condition other than a comparison's operand (6.1.4), a
type name on the outer braces of a data-mode document; an identifier in
brackets (`[port]`); `.&parent` or `.&super` other than after `&parent`
or `&super`; in a resolvable's header, a missing `->`, a float or char in a
bound; `=` for `==`, a chained comparison (`(a < b < c)`) or a reference in a
comparison (6.8).

**Files**: a `.crol` file given as a layer, or in a layer's directory
other than the project file; a `.crod` file read as a value document (a
project or schema file, by path, module path, URL or crate); a module path
that finds only the other mode's file; a `SourceId` that states any of
these (section 4).

**Reading**: an unknown document attribute, one after the first
entry, or more than one `schema` or `type`; `type` in data mode, with a
top-level type name, or on an expression; an alias that is a reserved
word; a spread at the data-mode root, or a data-mode document
that is not entries; `extends` or `variant` in value mode; a `schema` string that
is not a URL or crate; a module path that names nothing, both a file and
a directory, or goes above the root directory; a file loader that fails,
or lists a path that is not relative or a directory as a document (10.7);
a `variant` that names a group that is not open, or a variant
declared already outside that group;
a cycle of `extends`, or one that names the folder holding its document
or puts a subfolder before a document of the folder (7.1); two `use`s giving one name to different types; two definitions of a key under one condition in one layer;
patches to one key from two documents of a layer that are not in order and
meet (7.2);
a variant entry in a block without a fixed location, unless its condition
is on a resolvable's parameters alone (6.8); an unknown variant;
a condition that can never hold; `|`, `^`, `+`, parentheses or a comparison
in a reference's variant selector; a `+` list inside a condition; in a
resolvable's header, no parameter, a parameter twice or named like a bind, a
variant or a parameter of a resolvable around it, overlapping alternatives, an
empty range, values of two kinds, more than 4096 alternatives (6.8);
two documents with one path in a layer; `&name` with no visible bind;
two visible binds with one name, or a bind named like a template or
`self`, `parent`, `super`, `top`, `root` or `default`; a template defined twice; a value bind
inside a variant block; `#[type(...)]` on anything but a value bind,
twice on one, or another entry attribute; `#[scope]` twice on an entry, or
before a remove, spread or variant block; selectors after an id other than
`.name` and `["key"]` (5.1); an id as a root key (3.1); an entry bind at the
top level of a data-mode document; a bind on a remove, variant block,
spread, `..`, variant entry or inside a variant block; a variant
selector on `&`, `&default` or a constant.

**Evaluation**: `+` on something that is set; `-` or a path on something
that is not; declare or ensure on a list index or tuple element, set
on a missing index, removing a tuple element; a missing value referenced
outside `??`, or spread; a constant not given, outside `??` (6.1.4); `&default` without a schema; operators on the wrong kinds; integer overflow;
division by zero; a non-finite float; `~` on lists, scalars, different
type names; `.0` on a keyed value; an
integer key at the root; a spread of something that is not keyed;
`#[scope]` on a value that is not keyed; an id key that names nothing, two
id keys of a value that name one entry where it ends up, or one that names
another entry in the end than while its value was put together (3.2);
`&self`, `&parent`, `&top` or a bind in a block
without a location; `&parent` above the top level; `&top` at the top level or
in a value bind's own block; a cycle; a comparison of values that do not
compare, in a macro or a condition; `&level` in an alternative without that
parameter; a resolvable used where its value has no place, or in a value bind
inside a block (6.8).

**Composer**: `with_variant` with an undeclared variant (when no group
is open; with one, a variant the data does not declare either is an error
when composing) or a second choice in a group; more contexts than `max_contexts` without
`contexts`; an invalid or unevaluated context in `contexts` or
`CrolData::context`; variants declared twice; a parent cycle, or a parent
of another kind or group; `with_constant` (and `CrolReader::with_constant`,
`update_constants().set`) with a name that is not an identifier, given twice,
a value that does not serialize or holds a float that is not finite, or one
that does not fit the type the schema declares; a constant the schema declares
that is not given, or removed with `update_constants().remove` (6.1.4).

**Application** (deserializer and options): an integer key in a struct;
unknown fields; missing
fields, of a root struct on the composed root (4.1); a type name that does not match; a plain value where a
`crol::Resolvable` is expected, an alternative's value that does not fit
its key's type, and one that does not deserialize, named by the alternative
(10.15); a value of the wrong kind or
out of range; a plain string where `crol::Id` is required, and an id
where a `String` is; a string or integer key in a map keyed by `crol::Id`,
and an id key anywhere else (10.5); with `strict_ids`, an id that names
nothing; variant key rules (8.5). And the application's own checks.

**Warnings**: an id that names nothing (10.5), and with a schema a type
name on a map that nothing names (10.2), in `CrolData::warnings()`
and in tools. In tools: a document whose `schema` differs from the
project's; an `extends` naming something that is neither a lower layer
nor in the document's own layer; a constant with no stand-in value, and one
the schema does not declare where it declares some (12.5); and an id that names something only
through a `#[crol(scope)]` type, which the application's loader needs the
schema for (10.5).

---

## 14. Project structure and quality

### 14.1 Crates

| Crate              | Contents                                                                                                                                                                                                   |
| ------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `crol-syntax`      | lexer, error-recovering parser, lossless CST, typed AST, formatter                                                                                                                                         |
| `crol-eval`        | lowering to operations and chains, the evaluator, `Value`, diagnostics, fingerprint                                                                                                                        |
| `crol`             | facade: `CrolComposer`, `CrolConfig`, `CrolVariants`, `CrolLayer`, `CrolData`, `CrolDb`, serde `Deserializer` and `Serializer`, `from_str`, `to_string`                                                    |
| `crol-derive`      | `#[derive(Schema)]`, `#[derive(VariantName)]`, `#[derive(View)]`, `#[derive(Navigable)]` and `croxp!`, re-exported by `crol` with the feature `derive`; the `Schema` trait and model live in `crol` (10.9) |
| `crol-lsp`         | the language server, as a library (section 12.5)                                                                                                                                                           |
| `crol-cli`         | the `crol` binary, including `crol lsp`                                                                                                                                                                    |
| `tree-sitter-crol` | the tree-sitter grammar and its queries (12.6); not a Rust crate                                                                                                                                           |
| `editors/zed`      | the Zed extension (12.7)                                                                                                                                                                                   |
| `editors/helix`    | the Helix configuration (12.8)                                                                                                                                                                             |

Dependencies are kept small: `serde`, `blake3`, `indexmap`; a CST
library such as `rowan` in `crol-syntax`; `clap` and a diagnostic
renderer (e.g. `codespan-reporting`) in `crol-cli` only; `lsp-server`
and `lsp-types` in `crol-lsp` only; `syn` and `quote` in `crol-derive`. Minimum
supported Rust version: the latest stable at the first release, then
raised only in minor releases. `#![forbid(unsafe_code)]` in every crate.

### 14.2 Tests

- **Conformance suite** in `tests/cases/<name>/`: `layers/<n>-<name>/`
  directories of `.crod` files, optional `options.crol` (the `CrolConfig`
  fields, itself in CROL value mode), and either `expected.crod` (the
  evaluated data as `crol eval --all-contexts` prints it, which is
  data-mode) or
  `expected.errors` (diagnostics, one per line, as
  `file:line:col: message`). Every rule in this document should have at
  least one passing case and one error case. The rules of section 4 are
  about files rather than values, so they are tested on the file system
  and through file loaders (`crates/crol/tests/modes.rs`,
  `crates/crol-cli/tests/modes.rs`), and in the language server.
  `tests/syntax/` holds cases for the parser alone, `.crol` where a case
  only parses as a value document and `.crod` otherwise.
- **Round trips**: parse → print gives the input back byte for byte;
  `fmt` is idempotent; `to_string` → `from_str` gives back the value,
  for property-tested serde types.
- **Fuzzing** (`cargo fuzz`): the parser never panics; the evaluator
  never panics or loops on any parsed input.
- **Schema checks**: every conformance case with a schema is checked
  both by deserializing into test types and by `crol::check`, and both
  must give the same errors.
- **Grammars**: the tree-sitter grammar and the Rust parser accept and
  reject the same syntax cases (12.6).
- **Language server**: tested in memory (`lsp-server`'s in-memory
  connection) on fixtures with cursor markers (`$0`): diagnostics,
  hovers, completions, definitions, references and code actions at given
  positions, and edits followed by re-evaluation.
- **Determinism**: fingerprints of the conformance suite are checked in,
  and CI checks them on x86-64 and AArch64, Linux, macOS and Windows,
  and on `wasm32`.

### 14.3 Milestones

1. Lexer, parser, CST, AST, formatter; `crol fmt`.
2. Value mode: evaluation of one document without layers or variants,
   `from_str`, `to_string`; `crol from-ron`.
3. Layers and chains, late references, laziness and cycle detection;
   `crol check`, `crol eval`.
4. Variants; fingerprint; `crol fingerprint`.
5. Provenance and `crol explain`; diagnostics polish; performance target
   (12.3).
6. Tree-sitter grammar and the Zed extension with syntax support only
   (highlighting, brackets, indents, outline). It needs only milestone
   1's grammar, so it can be done alongside 2 to 5.
7. `Schema` trait, derive, schema file and `crol::check`; document
   attributes; the project file; `crol check` with a schema.
8. Language server: diagnostics, document symbols, formatting; the Zed
   extension starts it.
9. Hover, inlay hints and completion.
10. Navigation, code actions, rename of binds, semantic tokens;
    publishing the Zed extension.

### 14.4 Releases

The project is hosted at `https://github.com/DreamLogics/crol`. A tag
`vX.Y.Z` publishes the crates to crates.io and makes a GitHub release
with the `crol` binary for x86-64 and AArch64 Linux (`musl`, static),
macOS and Windows, as `crol-vX.Y.Z-<target triple>.tar.gz` (`.zip` on
Windows), with SHA-256 checksums. The Zed extension finds the asset for
its platform by that name. All crates share one version number.

### 14.5 Licence

All code, the grammar, the Zed extension and this specification are
dual-licensed under MIT and Apache-2.0, at the user's option, as is usual
for Rust crates. Dependencies must have licences compatible with both.

### 14.6 Versioning

The format is versioned with the crates. Before 1.0, any release may
change the format. From 1.0:

- a **patch** release fixes bugs: a document that the implementation
  accepted, rejected or evaluated contrary to this specification
  may change behaviour;
- a **minor** release may add syntax, attributes, options and
  operators, so that documents that were errors become valid, but never
  changes the meaning of a valid document or its fingerprint;
- a **major** release may change anything, with the changes listed in
  the changelog and, where possible, a `crol migrate` that rewrites
  documents.

The schema file format (`format`, section 10.10) and the fingerprint
encoding (`CROL1`, appendix B) have their own version numbers, raised
only in major releases.

---

## 15. Open questions

1. **Enums in paths.** Section 10.14 has no step into an enum's variant.
   Such a step can fail for what the data holds, unlike a field's.
2. **Active layers elsewhere.** `save` writes files. A program with a
   `FileLoader`, or layers in memory, needs something to save through.

---

## Appendix A. Design decisions

What this specification settled beyond the original concept, and why
where it is not obvious.

- Data mode and value mode (section 4); value mode makes CROL usable for
  single config files.
- Decided: the file shows its behaviour. There are still two modes, as they
  serve different purposes: a value document is one value, and a data
  document is operations on data shared by layers. A single mode was
  considered because it was hard to reason about what a given file would
  do, as the caller chose the mode. A file's extension now says it, `.crol`
  or `.crod`, so looking at its name is enough, and everything that reads
  it, the CLI and the language server included, agrees without being told.
  Extensions were chosen over a `#![layer(...)]` directive because layer
  assignment already lives in the project file, and a directive would be a
  second source of truth. Value mode has the plain extension, named after
  the language, because that is the more predictable choice, and a sensible
  default when a file does not specifically need the more advanced
  features; data mode is the opt-in, under a name of its own. A third
  extension would be the ambiguity again, so there is none, and before 1.0
  there is no compatibility fallback for names used earlier. A wrong
  extension is an error and never a skip, since the failure that matters
  is a layer quietly missing a document. Text has no extension, so
  `from_str` and the composer state the mode (section 4).
- Chars, `0o`/`0b` literals, `.0` tuple selectors.
- `self`, `parent`, `super`, `top`, `root` and `default` are keywords
  only after `&`.
- A line break separates entries, but not by ending expressions, as in
  Go or JavaScript's automatic semicolons (5.3). CROL's lines may start
  with an operator, and every file written with commas had to keep its
  meaning, so a line ends an entry only when the next one has the shape
  of an entry, which no expression could be followed by. That shape is
  read on one line, so the rule stays local to the eye and to the
  parser. Lists stay comma-only because elements have no such shape.
- One notation for structs and maps: keys are strings or integers,
  written bare (`port`, `"cache url"`, `12`), with `[key]` as the
  accessor in paths. Unit-variant, id, boolean and char keys are gone;
  enum and id map keys are written as strings (3.1, 5.1).
- Root keys are ids, written `web` or `"odd id"`.
- Definitions versus patches (7.2): a set that uses `&` is a patch, so
  several files may patch one key with `x: & ~ {...}`.
- `&` binding inside blocks, block locations, and `self`/`parent`
  defined (6.1).
- `~` takes any keyed value on the right (6.4).
- The defaults flag and defaulted fields replace "complete unless it
  spreads a value": a spread passes on the flag of what it spreads
  instead of always allowing defaults (3.1, 5.2). `Option` fields must
  be written unless the block has `..` (10.3).
- Laziness with shape and contents levels, and what counts as a cycle
  (7.5); `??` checks its left side to its own level only (6.5).
- String concatenation with numbers, chars and booleans (6.6).
- Decided: the number macros (6.7) are those whose results are exact or
  basic IEEE 754 operations: rounding, with or without a step, `clamp!`,
  `min!`, `max!` and `abs!`. Powers, `exp`, logarithms and trigonometry are
  left out, because their results in `libm` differ by platform and would
  break the fingerprint (7.6). `%` covers `mod`. They are macros and not
  functions because `min(a, b)` already reads as a named tuple. Stacked
  patches that would push a value out of its range (`& - 2` in three
  layers) are kept in it with `max!(& - 2, 0)` or `clamp!`.
- Variants are combinable: `Discrete` flags and `Grouped` alternatives,
  declared with `CrolVariants<T>`, where `T` may be the application's
  own type through `crol::VariantName` (8.1),
  contexts as sets of active variants, conditions with `!`, `&`, `|`,
  `^` and the `+` list, CSS-like specificity ordering, nesting as
  conjunction, and selectors in references that change the context (8).
- Variant selectors anywhere in a path, the `variant_keys` option, and
  where variant entries may appear in blocks (8).
- Layer and file ordering, and the fingerprint's encoding (7, appendix B).
- Serde mapping, including the newtype-variant rule for mixed-type root
  maps, `crol::Id`, and id use reporting (10).
- Decided: the name is CROL (Composable Rust Object Language), the extensions `.crod` and `.crol`.
- Decided: variant parents, declared by the application only (8.1, 8.3).
  This lets one variant's patch extend another's for the same key;
  applying another _key's_ patch stays out.
- Decided: a field written by a serde alias is present for the
  completeness rule; the deserializer learns aliases from the schema
  (10.2).
- Decided: a type can decide whether its fields need `..` to take their
  defaults (`#[crol(explicit_defaults)]`, 10.3). Needing it stays the
  default, and the attribute comes before `require_complete`; the
  deserializer learns it from the schema, and without one fails rather
  than load what the tools did not check.
- Decided: editor support is part of the project: a schema built from
  the type system through a `Schema` trait and derive, and written to a
  file by a test (10.9), not generated from source in `build.rs`, which
  could not see other crates' types, macros or defaults;
  `#![use(...)]` resolves clashing type names in a document and
  `#![schema(...)]` names a document's schema: a file, a URL, or a
  crate's published schema; `#![type(Name)]` types a braceless
  value-mode document; `#![extends(...)]` names the documents a
  document is written on top of, always followed by tools and by the
  loader with `load_extends` (4.1); a project file for tools (12.4), a language
  server shipped as `crol lsp` in the one binary (12.5), a tree-sitter
  grammar kept in step with the Rust parser (12.6), and a Zed extension
  (12.7).
- Decided: files are named by module paths (`::from::root`,
  `from::here`, `super::x`), never by file system paths, so documents
  are platform-agnostic (4.2). Code may also load by file system path.
- Decided: the Rust API is a builder, `CrolComposer`, configured by
  `CrolConfig`, that loads layers, chooses a context and composes
  straight into a Rust type (10.7).
- Decided: `&default` refers to a target's Rust default, recorded in the
  schema (6.1.3). The project file is `project.crol` (12.4). Licence
  MIT/Apache-2.0; the format is versioned with the crates (14.5, 14.6).
- Decided: no operator for removing several keys; a patch does it
  (`& ~ { -a, -b }`).
- Decided: no implicit `&name` lookup. `&self`, `&parent` (chained as
  `&parent.&parent`), `&top`, `&root` and binds (`name = key: ...` for an entry,
  `name := expr` for a value; templates are top-level value binds)
  instead; entries copied by a spread are evaluated at their new
  location (6.1).
- Decided: `&root` stays the whole document, and `&top` names the root
  entry a block is in, rather than `&root` changing meaning, which would
  have silently changed what existing documents read. `&super` is accepted
  as another spelling of `&parent`, since module paths go up with `super`
  (4.2) and both read naturally.
- Decided: resolvables (6.8, 10.15), for values that need context only the
  program has, such as a unit's level, which a variant cannot give since
  every unit has one of its own. Every alternative is evaluated with the data
  and resolving is a lookup, so only bounded parameter types are allowed:
  integers, strings and booleans, with the domain in the header as
  `|`-joined values and ranges, as a Rust pattern writes them; several
  parameters are allowed. A parameter is read as `&param`, in the namespace of
  binds, as `$` stays for constants. The earlier non-goal of no comparisons
  is revised: `<...>` stays the variant selector, and comparisons are
  contained so that they never conflict with it. In conditions they are
  parenthesised atoms whose operands are parameters, literals and constants,
  never data, so that which entries apply never depends on evaluated values;
  each counts 1 for specificity. In expressions every comparison is a macro,
  `eq!`, `ne!`, `lt!`, `le!`, `gt!` and `ge!`, so that `<` never clashes with
  a selector. Rust resolves with a positional tuple in header order. Later
  layers may change the header in any way, narrowing included: the last
  header decides, and an entry that can no longer apply is a warning, since an
  error would make narrowing impossible. An alternative is evaluated as a
  context is, so references in it see it, and an operation on a resolvable is
  done in each alternative, at the nearest place, rather than being an
  error. A plain value where a `Resolvable` is expected stays an error, as
  taking it for every key would hide a missing header.

## Appendix B. Canonical encoding

Used for the fingerprint only. All integers in lengths and counts are
unsigned LEB128. Each value is a tag byte and a payload:

| Tag    | Value                                     | Payload                                                                                                                                                                                                                                                                                                |
| ------ | ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `0x00` | `()`                                      | none                                                                                                                                                                                                                                                                                                   |
| `0x01` | boolean                                   | `0x00` or `0x01`                                                                                                                                                                                                                                                                                       |
| `0x02` | integer                                   | 16 bytes, two's complement, little-endian                                                                                                                                                                                                                                                              |
| `0x03` | float                                     | 8 bytes, IEEE bits, little-endian                                                                                                                                                                                                                                                                      |
| `0x04` | char                                      | 4 bytes, scalar value, little-endian                                                                                                                                                                                                                                                                   |
| `0x05` | string                                    | length, UTF-8 bytes                                                                                                                                                                                                                                                                                    |
| `0x06` | id of one key, not from the root (`@web`) | length, UTF-8 bytes                                                                                                                                                                                                                                                                                    |
| `0x07` | list                                      | count, values                                                                                                                                                                                                                                                                                          |
| `0x08` | tuple                                     | count, values                                                                                                                                                                                                                                                                                          |
| `0x09` | unit name                                 | name                                                                                                                                                                                                                                                                                                   |
| `0x0A` | named tuple                               | name, count, values                                                                                                                                                                                                                                                                                    |
| `0x0B` | keyed value                               | name (empty for none), flag byte (bit 0 the defaults flag, bit 1 the scope flag), count of defaulted keys and the keys (integers ascending, then strings in byte order, then ids, those not from the root first, by their keys), count of entries, then per entry its key and value in insertion order |
| `0x0C` | any other id (`@a.b`, `@::a`)             | `0x01` if from the root else `0x00`, count of keys, then each key as a name                                                                                                                                                                                                                            |
| `0x0D` | resolvable (section 6.8)                  | count of parameters, then for each its name, the count of its values and each value (as an integer, string or boolean value), in domain order; then the count of alternatives and each alternative's value in domain order, identical ones as many times as they are there                              |

A name is a length and UTF-8 bytes. A key is encoded as a value (tag
`0x02` or `0x05`, and for an id key `0x06` or `0x0C`, the id as the value
has it: section 3.1). The data is encoded as: the byte string `CROL1`; the
count of root keys, then each key (as a string) and value in root order;
the count of evaluated non-base contexts, then for each context, ordered
by its sorted list of chosen variant names (ancestors left out): that
list (count, names), the count of keys that differ from the base or
exist only on one side, and each such key with a byte `0x00` (removed in
the context) or `0x01` and its value, in root order with context-only
keys after.

Data with a `..` at the root in any evaluated context (section 7.4) is
encoded the same way, with three changes: the byte string is `CROLR1`; a flag
byte for the base's root follows it; and a flag byte for the context's root
follows each context's keys. Data without one is unchanged by this, so a
fingerprint changes only when such a `..` is written, and one written in another
layer gives the same fingerprint. A root's removed keys are not encoded: they
are the keys it does not have. The value of a value document, which has no root
keys or contexts, is encoded as: the byte string `CROLV1`, then the value.
