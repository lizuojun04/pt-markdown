//! Ordered data for terminal tables and trees. No terminal styles or file I/O.
#![forbid(unsafe_code)]
mod yaml;
pub use yaml::members as yaml_members;
pub use yaml::parse as yaml;

mod delimited;
pub use delimited::delimited;
use pt_document::Value;

fn json_value(v: serde_json::Value) -> Value {
    use serde_json::Value as J;
    match v {
        J::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, json_value(v))).collect()),
        J::Array(a) => Value::Array(a.into_iter().map(json_value).collect()),
        J::String(s) => Value::Text(s),
        J::Number(n) => Value::Number(n.to_string()),
        J::Bool(b) => Value::Bool(b),
        J::Null => Value::Null,
    }
}

fn toml_value(v: toml::Value) -> Value {
    use toml::Value as T;
    match v {
        T::Table(o) => Value::Object(o.into_iter().map(|(k, v)| (k, toml_value(v))).collect()),
        T::Array(a) => Value::Array(a.into_iter().map(toml_value).collect()),
        T::String(s) => Value::Text(s),
        T::Integer(n) => Value::Number(n.to_string()),
        T::Float(n) => Value::Number(n.to_string()),
        T::Boolean(b) => Value::Bool(b),
        T::Datetime(d) => Value::Date(d.to_string()),
    }
}

pub fn json(source: &str) -> Result<Value, String> {
    serde_json::from_str::<serde_json::Value>(source)
        .map(json_value)
        .map_err(|e| e.to_string())
}
pub fn toml(source: &str) -> Result<Value, String> {
    toml::from_str::<toml::Table>(source)
        .map(|v| toml_value(toml::Value::Table(v)))
        .map_err(|e| e.to_string())
}
