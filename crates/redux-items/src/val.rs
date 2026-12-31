use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Val {
    #[default]
    Nil,
    Bool(bool),
    Num(f64),
    Str(Arc<str>),
    Table(Box<Table>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub list: Vec<Val>,
    pub map: BTreeMap<Arc<str>, Val>,
}

static NIL: Val = Val::Nil;

impl Val {
    pub fn str(text: impl AsRef<str>) -> Self {
        Val::Str(Arc::from(text.as_ref()))
    }

    pub fn table(entries: impl IntoIterator<Item = (&'static str, Val)>) -> Self {
        Val::Table(Box::new(Table {
            list: Vec::new(),
            map: entries.into_iter().map(|(k, v)| (Arc::from(k), v)).collect(),
        }))
    }

    pub fn list(items: Vec<Val>) -> Self {
        Val::Table(Box::new(Table { list: items, map: BTreeMap::new() }))
    }

    pub fn get(&self, key: &str) -> &Val {
        match self {
            Val::Table(t) => t.map.get(key).unwrap_or(&NIL),
            _ => &NIL,
        }
    }

    pub fn has(&self, key: &str) -> bool {
        !matches!(self.get(key), Val::Nil)
    }

    pub fn truthy(&self) -> bool {
        !matches!(self, Val::Nil | Val::Bool(false))
    }

    pub fn is_nil(&self) -> bool {
        matches!(self, Val::Nil)
    }

    pub fn is_table(&self) -> bool {
        matches!(self, Val::Table(_))
    }

    pub fn items(&self) -> &[Val] {
        match self {
            Val::Table(t) => &t.list,
            _ => &[],
        }
    }

    pub fn entries(&self) -> impl Iterator<Item = (&str, &Val)> {
        let map = match self {
            Val::Table(t) => Some(&t.map),
            _ => None,
        };
        map.into_iter().flatten().map(|(k, v)| (&**k, v))
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Val::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_num(&self) -> Option<f64> {
        match self {
            Val::Num(n) => Some(*n),
            _ => None,
        }
    }

    pub fn set(&mut self, key: &str, value: Val) {
        if let Val::Table(t) = self {
            t.map.insert(Arc::from(key), value);
        }
    }

    pub fn strings(&self) -> Vec<String> {
        self.items().iter().filter_map(|v| v.as_str().map(str::to_string)).collect()
    }
}

struct ValVisitor;

impl<'de> Visitor<'de> for ValVisitor {
    type Value = Val;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a value")
    }

    fn visit_bool<E>(self, v: bool) -> Result<Val, E> {
        Ok(Val::Bool(v))
    }

    fn visit_i64<E>(self, v: i64) -> Result<Val, E> {
        Ok(Val::Num(v as f64))
    }

    fn visit_u64<E>(self, v: u64) -> Result<Val, E> {
        Ok(Val::Num(v as f64))
    }

    fn visit_f64<E>(self, v: f64) -> Result<Val, E> {
        Ok(Val::Num(if v >= 1e308 { f64::INFINITY } else { v }))
    }

    fn visit_str<E>(self, v: &str) -> Result<Val, E> {
        Ok(Val::str(v))
    }

    fn visit_unit<E>(self) -> Result<Val, E> {
        Ok(Val::Nil)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Val, A::Error> {
        let mut list = Vec::new();
        while let Some(v) = seq.next_element()? {
            list.push(v);
        }
        Ok(Val::list(list))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Val, A::Error> {
        let mut table = Table::default();
        while let Some(key) = access.next_key::<String>()? {
            let value: Val = access.next_value()?;
            if key == "#" {
                if let Val::Table(inner) = value {
                    table.list = inner.list;
                }
            } else {
                table.map.insert(Arc::from(key), value);
            }
        }
        Ok(Val::Table(Box::new(table)))
    }
}

impl<'de> Deserialize<'de> for Val {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(ValVisitor)
    }
}

impl fmt::Display for Val {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Val::Nil => f.write_str("nil"),
            Val::Bool(b) => write!(f, "{b}"),
            Val::Num(n) => f.write_str(&crate::number::text(*n)),
            Val::Str(s) => write!(f, "{s:?}"),
            Val::Table(t) => {
                f.write_str("{")?;
                for v in &t.list {
                    write!(f, "{v} ")?;
                }
                for (k, v) in &t.map {
                    write!(f, "{k}={v} ")?;
                }
                f.write_str("}")
            }
        }
    }
}
