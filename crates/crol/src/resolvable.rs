//! `crol::Resolvable` (`SPEC.md` 10.15): a value for every combination of a
//! few bounded parameters, picked with [`Resolvable::resolve`].

use std::cell::Cell;
use std::fmt;
use std::marker::PhantomData;

use crol_eval::ParamValue;
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::ser::{Serialize, SerializeMap, SerializeTuple, Serializer};

/// The newtype name through which `Resolvable` and the CROL deserializer and
/// serializer recognize each other. Other formats see a map from each key to
/// its value.
pub(crate) const RESOLVABLE_TOKEN: &str = "$crol::Resolvable";

thread_local! {
    /// Set by the CROL serializer just before it serializes what a
    /// `Resolvable` gives it: its header and values, rather than the map
    /// other formats see.
    pub(crate) static SERIALIZING_PARTS: Cell<bool> = const { Cell::new(false) };
}

/// A value for every alternative of a few bounded parameters (`SPEC.md`
/// 6.8), such as a unit's stats at each upgrade level:
///
/// ```crol
/// +artillery: \level in 0..3, elite -> Unit {
///     hit_points: 120 + &level * 30,
///     speed: 1.0,
///     speed<elite & (level == 2)>: & * 1.1,
///     ..
/// },
/// ```
///
/// `K` is the parameter's type (`u32`, `bool`, `String`, or an enum that
/// deserializes from the names), or a tuple of them in header order for
/// several parameters; `T` is the value's type:
///
/// ```
/// # use serde::Deserialize;
/// #[derive(Debug, Deserialize)]
/// struct Unit { hit_points: u32 }
///
/// let units: crol::Resolvable<(u32, bool), Unit> =
///     crol::from_str(r"\level in 0..3, elite -> Unit { hit_points: 120 + &level * 30 }")?;
/// assert_eq!(units.resolve((1, true)).unwrap().hit_points, 150);
/// assert!(units.resolve((3, true)).is_none());
/// # Ok::<(), crol::Error>(())
/// ```
///
/// Every alternative is evaluated when the data is, so resolving is a
/// lookup. Identical alternatives are stored once. Deserializing checks
/// that every value of the domain fits `K` and that every alternative
/// deserializes as `T`; an error names the alternative:
/// `artillery (level = 2, elite = true): missing field speed`. A plain value
/// where a `Resolvable` is expected is an error.
///
/// Other serde formats see a map from each key to its value, a tuple key as
/// a list, and read it back from one. Read from them, it has no parameter
/// names, so the CROL serializer cannot write it.
#[derive(Clone, PartialEq)]
pub struct Resolvable<K, T> {
    /// The parameters' names, in header order, and each one's values in
    /// domain order; empty if it was read from another format.
    params: Vec<(String, Vec<ParamValue>)>,
    /// Each alternative's key, in domain order.
    keys: Vec<K>,
    /// The distinct values.
    values: Vec<T>,
    /// For each alternative, the index of its value.
    alternatives: Vec<usize>,
}

impl<K: fmt::Debug, T: fmt::Debug> fmt::Debug for Resolvable<K, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<K, T> Resolvable<K, T> {
    /// The value of an alternative; `None` outside the domain.
    pub fn resolve(&self, key: K) -> Option<&T>
    where
        K: PartialEq,
    {
        self.get(&key)
    }

    /// [`resolve`](Self::resolve), with the key borrowed.
    pub fn get(&self, key: &K) -> Option<&T>
    where
        K: PartialEq,
    {
        let index = self.keys.iter().position(|k| k == key)?;
        self.values.get(self.alternatives[index])
    }

    /// Each alternative's key and value, in domain order: the first
    /// parameter varies slowest.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&K, &T)> {
        self.keys
            .iter()
            .zip(&self.alternatives)
            .map(|(key, &index)| (key, &self.values[index]))
    }

    /// The domain: each alternative's key, in domain order.
    pub fn keys(&self) -> impl ExactSizeIterator<Item = &K> {
        self.keys.iter()
    }

    /// The distinct values, each once, in the order their first alternatives
    /// come in.
    pub fn values(&self) -> &[T] {
        &self.values
    }

    /// How many alternatives there are.
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// Whether there are no alternatives, as only one read from another
    /// format can be.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// The parameters' names, in header order; none if it was read from
    /// another format.
    pub fn params(&self) -> impl ExactSizeIterator<Item = &str> {
        self.params.iter().map(|(name, _)| name.as_str())
    }

    /// The values of the parameter `name`, in domain order.
    pub fn domain(&self, name: &str) -> Option<&[ParamValue]> {
        self.params
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, values)| values.as_slice())
    }

    /// Each alternative's value through `f`, which is called once for each
    /// distinct value.
    pub fn map<U>(self, f: impl FnMut(T) -> U) -> Resolvable<K, U> {
        Resolvable {
            params: self.params,
            keys: self.keys,
            values: self.values.into_iter().map(f).collect(),
            alternatives: self.alternatives,
        }
    }

    /// A resolvable over parameters with these names and values: `f` gives
    /// the value of each alternative, in domain order (the first parameter
    /// varies slowest). Each key is what the parameters' values deserialize
    /// to as `K`, as they would from data.
    pub fn from_fn<N, V, I>(
        params: impl IntoIterator<Item = (N, I)>,
        mut f: impl FnMut(&K) -> T,
    ) -> Result<Self, crate::Error>
    where
        N: Into<String>,
        I: IntoIterator<Item = V>,
        V: Into<ParamValue>,
        K: de::DeserializeOwned,
    {
        let params: Vec<(String, Vec<ParamValue>)> = params
            .into_iter()
            .map(|(name, values)| (name.into(), values.into_iter().map(Into::into).collect()))
            .collect();
        let header = crol_eval::Resolvable {
            params: params
                .iter()
                .map(|(name, values)| crol_eval::ResolvableParam {
                    name: name.as_str().into(),
                    values: values.clone(),
                })
                .collect(),
            values: Vec::new(),
            alternatives: Vec::new(),
        };
        let mut keys = Vec::new();
        let mut values = Vec::new();
        for alternative in header.keys() {
            let key = key_of(&alternative).map_err(|e| {
                crate::Error::new(format!(
                    "{}: {e}",
                    describe_alternative(&header.params, &alternative)
                ))
            })?;
            values.push(f(&key));
            keys.push(key);
        }
        let alternatives = (0..values.len()).collect();
        Ok(Resolvable {
            params,
            keys,
            values,
            alternatives,
        })
    }

    pub(crate) fn from_parts(
        params: Vec<(String, Vec<ParamValue>)>,
        keys: Vec<K>,
        values: Vec<T>,
        alternatives: Vec<usize>,
    ) -> Self {
        Resolvable {
            params,
            keys,
            values,
            alternatives,
        }
    }
}

/// An alternative, as errors name it: `level = 2, elite = true`.
pub(crate) fn describe_alternative(
    params: &[crol_eval::ResolvableParam],
    values: &[ParamValue],
) -> String {
    let parts: Vec<String> = params
        .iter()
        .zip(values)
        .map(|(p, v)| format!("{} = {v}", p.name))
        .collect();
    parts.join(", ")
}

/// What an alternative's parameter values deserialize to as a key: the one
/// value, or a tuple of them.
pub(crate) fn key_of<K: de::DeserializeOwned>(values: &[ParamValue]) -> Result<K, crate::Error> {
    match values {
        [one] => K::deserialize(ParamDeserializer(one)),
        many => K::deserialize(de::value::SeqDeserializer::<_, crate::Error>::new(
            many.iter().map(ParamDeserializer),
        )),
    }
}

/// Deserializes a parameter's value.
pub(crate) struct ParamDeserializer<'a>(pub(crate) &'a ParamValue);

impl<'de> de::IntoDeserializer<'de, crate::Error> for ParamDeserializer<'_> {
    type Deserializer = Self;

    fn into_deserializer(self) -> Self {
        self
    }
}

impl<'de> Deserializer<'de> for ParamDeserializer<'_> {
    type Error = crate::Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, crate::Error> {
        match self.0 {
            ParamValue::Int(i) => match (i64::try_from(*i), u64::try_from(*i)) {
                (Ok(i), _) => visitor.visit_i64(i),
                (_, Ok(u)) => visitor.visit_u64(u),
                _ => visitor.visit_i128(*i),
            },
            ParamValue::Str(s) => visitor.visit_str(s),
            ParamValue::Bool(b) => visitor.visit_bool(*b),
        }
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, crate::Error> {
        match self.0 {
            ParamValue::Str(s) => {
                visitor.visit_enum(de::value::StrDeserializer::<crate::Error>::new(s))
            }
            _ => self.deserialize_any(visitor),
        }
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map struct identifier ignored_any
    }
}

/// Written as its header and values by the CROL serializer, and as a map
/// from each key to its value by other formats (`SPEC.md` 10.8).
impl<K: Serialize, T: Serialize> Serialize for Resolvable<K, T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_newtype_struct(RESOLVABLE_TOKEN, &Form(self))
    }
}

struct Form<'r, K, T>(&'r Resolvable<K, T>);

impl<K: Serialize, T: Serialize> Serialize for Form<'_, K, T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let resolvable = self.0;
        if SERIALIZING_PARTS.with(|parts| parts.replace(false)) {
            // The names, each parameter's values, and each alternative's
            // value, which the CROL serializer makes a resolvable of.
            let names: Vec<&str> = resolvable.params().collect();
            let domains: Vec<Vec<ParamSer<'_>>> = resolvable
                .params
                .iter()
                .map(|(_, values)| values.iter().map(ParamSer).collect())
                .collect();
            let values: Vec<&T> = resolvable.iter().map(|(_, value)| value).collect();
            let mut tuple = serializer.serialize_tuple(3)?;
            tuple.serialize_element(&names)?;
            tuple.serialize_element(&domains)?;
            tuple.serialize_element(&values)?;
            return tuple.end();
        }
        let mut map = serializer.serialize_map(Some(resolvable.len()))?;
        for (key, value) in resolvable.iter() {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

struct ParamSer<'a>(&'a ParamValue);

impl Serialize for ParamSer<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            ParamValue::Int(i) => serializer.serialize_i128(*i),
            ParamValue::Str(s) => serializer.serialize_str(s),
            ParamValue::Bool(b) => serializer.serialize_bool(*b),
        }
    }
}

impl<'de, K: Deserialize<'de>, T: Deserialize<'de>> Deserialize<'de> for Resolvable<K, T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_newtype_struct(RESOLVABLE_TOKEN, ResolvableVisitor(PhantomData))
    }
}

struct ResolvableVisitor<K, T>(PhantomData<(K, T)>);

impl<'de, K: Deserialize<'de>, T: Deserialize<'de>> Visitor<'de> for ResolvableVisitor<K, T> {
    type Value = Resolvable<K, T>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a resolvable (`\\params -> value`)")
    }

    /// Another format: the map it wrote.
    fn visit_newtype_struct<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_map(self)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut keys = Vec::new();
        let mut values = Vec::new();
        while let Some((key, value)) = map.next_entry::<K, T>()? {
            keys.push(key);
            values.push(value);
        }
        let alternatives = (0..values.len()).collect();
        Ok(Resolvable::from_parts(
            Vec::new(),
            keys,
            values,
            alternatives,
        ))
    }

    /// The CROL deserializer: the names, the domains, the keys, the
    /// distinct values and each alternative's index into them.
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let missing = || de::Error::custom("internal error: a resolvable's parts are missing");
        let names: Vec<String> = seq.next_element()?.ok_or_else(missing)?;
        let domains: Vec<Vec<ParamValueDe>> = seq.next_element()?.ok_or_else(missing)?;
        let keys: Vec<K> = seq.next_element()?.ok_or_else(missing)?;
        let values: Vec<T> = seq.next_element()?.ok_or_else(missing)?;
        let alternatives: Vec<usize> = seq.next_element()?.ok_or_else(missing)?;
        let params = names
            .into_iter()
            .zip(domains)
            .map(|(name, values)| (name, values.into_iter().map(|v| v.0).collect()))
            .collect();
        Ok(Resolvable::from_parts(params, keys, values, alternatives))
    }
}

/// A parameter's value, read back.
struct ParamValueDe(ParamValue);

impl<'de> Deserialize<'de> for ParamValueDe {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V;

        impl<'de> Visitor<'de> for V {
            type Value = ParamValueDe;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an integer, a string or a boolean")
            }

            fn visit_i64<E: de::Error>(self, v: i64) -> Result<ParamValueDe, E> {
                Ok(ParamValueDe(ParamValue::Int(v.into())))
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<ParamValueDe, E> {
                Ok(ParamValueDe(ParamValue::Int(v.into())))
            }

            fn visit_i128<E: de::Error>(self, v: i128) -> Result<ParamValueDe, E> {
                Ok(ParamValueDe(ParamValue::Int(v)))
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<ParamValueDe, E> {
                Ok(ParamValueDe(ParamValue::Str(v.into())))
            }

            fn visit_bool<E: de::Error>(self, v: bool) -> Result<ParamValueDe, E> {
                Ok(ParamValueDe(ParamValue::Bool(v)))
            }
        }

        deserializer.deserialize_any(V)
    }
}
