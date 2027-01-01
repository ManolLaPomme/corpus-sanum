//! Conversion between JSON values and Loro values.

use loro::LoroValue;
use serde_json::{Map, Number, Value};

pub fn to_loro(v: &Value) -> LoroValue {
    match v {
        Value::Null => LoroValue::Null,
        Value::Bool(b) => LoroValue::Bool(*b),
        Value::Number(n) => match n.as_i64() {
            Some(i) => LoroValue::I64(i),
            None => LoroValue::Double(n.as_f64().unwrap_or_default()),
        },
        Value::String(s) => LoroValue::String(s.as_str().into()),
        Value::Array(a) => LoroValue::List(a.iter().map(to_loro).collect::<Vec<_>>().into()),
        Value::Object(o) => LoroValue::Map(
            o.iter()
                .map(|(k, v)| (k.clone(), to_loro(v)))
                .collect::<std::collections::HashMap<_, _>>()
                .into(),
        ),
    }
}

pub fn from_loro(v: &LoroValue) -> Value {
    match v {
        LoroValue::Null => Value::Null,
        LoroValue::Bool(b) => Value::Bool(*b),
        LoroValue::I64(i) => Value::Number((*i).into()),
        LoroValue::Double(d) => Number::from_f64(*d)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        LoroValue::String(s) => Value::String(s.to_string()),
        LoroValue::Binary(b) => {
            Value::Array(b.iter().map(|x| Value::Number((*x).into())).collect())
        }
        LoroValue::List(l) => Value::Array(l.iter().map(from_loro).collect()),
        LoroValue::Map(m) => {
            // Sorted keys: the same data always gives the same JSON text.
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            let mut o = Map::new();
            for k in keys {
                o.insert(k.clone(), from_loro(&m[k]));
            }
            Value::Object(o)
        }
        LoroValue::Container(_) => Value::Null,
    }
}

/// Sort object keys recursively, so two equal values print the same.
pub fn canonical(v: &Value) -> Value {
    match v {
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            let mut m = Map::new();
            for k in keys {
                m.insert(k.clone(), canonical(&o[k]));
            }
            Value::Object(m)
        }
        Value::Array(a) => Value::Array(a.iter().map(canonical).collect()),
        x => x.clone(),
    }
}
