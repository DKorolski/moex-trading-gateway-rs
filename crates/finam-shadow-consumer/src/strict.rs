// Read-only adapter mirror. Source: crates/finam-md-gateway/src/protocol/strict.rs @1297708a; no source mutation.
//! Reject duplicate JSON keys before converting FINAM envelope/payload DTOs.
use finam_md_gateway::{Error, Result};
use serde::{
    de::{Error as _, MapAccess, SeqAccess, Visitor},
    Deserialize, Deserializer,
};
use serde_json::{Map, Number, Value};
struct Checked(Value);
impl<'de> Deserialize<'de> for Checked {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Checked;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("JSON without duplicate keys")
            }
            fn visit_bool<E: serde::de::Error>(self, v: bool) -> std::result::Result<Checked, E> {
                Ok(Checked(Value::Bool(v)))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> std::result::Result<Checked, E> {
                Ok(Checked(Value::Number(v.into())))
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> std::result::Result<Checked, E> {
                Ok(Checked(Value::Number(v.into())))
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> std::result::Result<Checked, E> {
                Ok(Checked(Value::Number(
                    Number::from_f64(v).ok_or_else(|| E::custom("nonfinite"))?,
                )))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> std::result::Result<Checked, E> {
                Ok(Checked(Value::String(v.into())))
            }
            fn visit_string<E: serde::de::Error>(
                self,
                v: String,
            ) -> std::result::Result<Checked, E> {
                Ok(Checked(Value::String(v)))
            }
            fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<Checked, E> {
                Ok(Checked(Value::Null))
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut a: A,
            ) -> std::result::Result<Checked, A::Error> {
                let mut rows = Vec::new();
                while let Some(Checked(v)) = a.next_element()? {
                    rows.push(v);
                }
                Ok(Checked(Value::Array(rows)))
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut a: A,
            ) -> std::result::Result<Checked, A::Error> {
                let mut map = Map::new();
                while let Some((k, Checked(v))) = a.next_entry::<String, Checked>()? {
                    if map.insert(k, v).is_some() {
                        return Err(A::Error::custom("duplicate"));
                    }
                }
                Ok(Checked(Value::Object(map)))
            }
        }
        d.deserialize_any(V)
    }
}
pub(crate) fn parse(s: &str) -> Result<Value> {
    serde_json::from_str::<Checked>(s)
        .map(|v| v.0)
        .map_err(|_| Error::Protocol)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_duplicates_and_trailing_text_refused() {
        for s in [
            r#"{"x":1,"x":2}"#,
            r#"{"a":[{"x":1,"x":2}]}"#,
            r#"{"x":1}{}"#,
        ] {
            assert!(parse(s).is_err());
        }
        assert!(parse(r#"{"x":[null,true,"value",2.5]}"#).is_ok());
    }
}
