//! Predict impossible interface expansions before constructing the descriptor
//! trees. Bounds only reject known overflows. They never admit a schema.
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Lower bounds in both UTF-8 bytes and UTF-16 code units of compact JSON.
pub struct Estimate {
    pub signatures: usize,
    pub named: usize,
    oversized: BTreeSet<String>,
}

impl Estimate {
    /// Acyclic records whose expanded schema is guaranteed to exceed the
    /// existing wire validation budget, even when nothing exports them.
    pub fn exceeds_wire_budget(&self, name: &str) -> bool {
        self.oversized.contains(name)
    }
}

/// Count each acyclic record once, adding its size for every occurrence.
/// Cycles and uncertain roots always fall through to the ordinary validator.
pub fn estimate<'a, T: Serialize + 'a>(
    types: impl IntoIterator<Item = &'a T>,
    records: &Value,
    enums: &Value,
    ids: &Value,
) -> Result<Estimate, String> {
    let mut sizes = Sizes {
        records,
        enums,
        ids: ids
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect(),
        memo: BTreeMap::new(),
    };
    let mut result = Estimate {
        signatures: 0,
        named: 0,
        oversized: BTreeSet::new(),
    };
    for ty in types {
        let ty = serde_json::to_value(ty).map_err(|e| e.to_string())?;
        if let Some(t) = sizes.ty(&ty, 0) {
            result.signatures = result.signatures.saturating_add(t.units);
        }
    }
    if let Some(records) = records.as_object() {
        for name in records.keys() {
            if let Some(t) = sizes.named(name, 0) {
                result.named = result.named.saturating_add(t.units);
                if t.nodes > crate::value_wire::MAX_SCHEMA_NODES {
                    result.oversized.insert(name.clone());
                }
            }
        }
    }
    Ok(result)
}

#[derive(Clone, Copy)]
struct Size {
    units: usize,
    nodes: usize,
    height: usize,
}

impl Size {
    fn root(units: usize) -> Self {
        Self {
            units,
            nodes: 1,
            height: 0,
        }
    }
    fn child(&mut self, other: Self) {
        self.units = self.units.saturating_add(other.units);
        self.nodes = self.nodes.saturating_add(other.nodes);
        self.height = self.height.max(other.height + 1);
    }
}

struct Sizes<'a> {
    records: &'a Value,
    enums: &'a Value,
    ids: BTreeSet<&'a str>,
    memo: BTreeMap<&'a str, Option<Size>>,
}

impl Sizes<'_> {
    fn ty(&mut self, ty: &Value, depth: usize) -> Option<Size> {
        if depth > crate::MAX_TYPE_DEPTH {
            return None;
        }
        // Every supported node needs at least this much punctuation and text.
        let mut size = Size::root(r#"{"kind":"int"}"#.len());
        if let Some(name) = ty.as_str() {
            return matches!(
                name,
                "U32" | "I32" | "U64" | "Int" | "Bool" | "String" | "F32" | "F64" | "Unit"
            )
            .then_some(size);
        }
        let obj = ty.as_object()?;
        if obj.len() != 1 {
            return None;
        }
        let (kind, arg) = obj.iter().next()?;
        match kind.as_str() {
            "Named" => return self.named(arg.as_str()?, depth),
            "Map" | "Buffer" => {} // the temporary descriptor is a leaf
            "List" | "Option" => size.child(self.ty(arg, depth + 1)?),
            "Vector" => size.child(self.ty(arg.get(0)?, depth + 1)?),
            "Result" => {
                size.child(self.ty(arg.get(0)?, depth + 1)?);
                size.child(self.ty(arg.get(1)?, depth + 1)?);
            }
            _ => return None,
        }
        Some(size)
    }

    fn named(&mut self, name: &str, depth: usize) -> Option<Size> {
        if self.ids.contains(name) || name == "ArithmeticError" || self.enums.get(name).is_some() {
            return Some(Size::root(
                r#"{"kind":"id","name":""}"#
                    .len()
                    .saturating_add(name.encode_utf16().count()),
            ));
        }
        if let Some(size) = self.memo.get(name) {
            return size.filter(|s| s.height + depth <= crate::MAX_TYPE_DEPTH);
        }
        let (key, fields) = self.records.as_object()?.get_key_value(name)?;
        // A back edge abandons this sum. Its height and size could depend on
        // which ancestor becomes a reference in the actual descriptor.
        self.memo.insert(key, None);
        let mut size = Size::root(
            r#"{"kind":"record","name":"","fields":[]}"#
                .len()
                .saturating_add(key.encode_utf16().count()),
        );
        for field in fields.as_array()? {
            // Escaping a field name can only add code units.
            let n = field.get(0)?.as_str()?;
            size.units = size
                .units
                .saturating_add(r#"{"name":"","type":}"#.len())
                .saturating_add(n.encode_utf16().count());
            size.child(self.ty(field.get(1)?, depth + 1)?);
        }
        self.memo.insert(key, Some(size));
        Some(size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn counts_repeated_edges_without_expanding_them() {
        let mut records = json!({"T0":[["x","F32"]]});
        for i in 1..=27 {
            let child = json!({"Named":format!("T{}", i - 1)});
            records[format!("T{i}")] = json!([["a", child], ["b", child]]);
        }
        let types = [json!({"Named":"T27"})];
        let size = estimate(&types, &records, &json!({}), &json!([])).unwrap();
        assert!(size.exceeds_wire_budget("T27"));
        assert!(!size.exceeds_wire_budget("T15"));
        assert!(size.exceeds_wire_budget("T16"));
        assert!(size.signatures >= 8_000_000_000u64.min(usize::MAX as u64) as usize);
        let twice = estimate(types.iter().chain(&types), &records, &json!({}), &json!([])).unwrap();
        assert_eq!(twice.signatures, size.signatures.saturating_mul(2));
    }

    #[test]
    fn lower_bound_holds_for_escaped_names_wrappers_and_recursive_declarations() {
        let records = json!({
            "Pair":[["a\n🍎","F64"],["b",{"List":{"Named":"Eye"}}]],
            "Eye":[["c",{"Option":"Bool"}]],
            "A":[["b",{"Named":"B"}],["x",{"Named":"Pair"}]],
            "B":[["a",{"Named":"A"}]],
            "Id":[["x",{"Named":"Pair"}]],
            "Color":[["x",{"Named":"Pair"}]]
        });
        let enums = json!({"Color":["Red","Green"]});
        let ids = json!(["Id"]);
        let mut types = vec![
            json!({"Named":"A"}),
            json!({"Named":"Pair"}),
            json!({"Named":"B"}),
            json!({"Named":"Id"}),
            json!({"Named":"Color"}),
            json!({"Named":"ArithmeticError"}),
            json!({"Result":[{"Vector":[{"Named":"Pair"},8]},{"Named":"Eye"}]}),
            json!({"Buffer":{"Named":"Pair"}}),
            json!({"Map":["F32","String"]}),
        ];
        let actual = types
            .iter()
            .map(|t| {
                let text = crate::describe(t, &records, &enums, &ids)
                    .unwrap()
                    .to_string();
                text.len().min(text.encode_utf16().count())
            })
            .sum::<usize>();
        for _ in 0..types.len() {
            let bound = estimate(&types, &records, &enums, &ids).unwrap();
            assert!((100..=actual).contains(&bound.signatures));
            assert!(!bound.exceeds_wire_budget("A"));
            types.rotate_left(1);
        }
    }
    #[test]
    fn recursion_and_unknown_records_never_prove_an_overflow() {
        let records = json!({
            "A":[["child",{"Named":"B"}]],
            "B":[["parent",{"Option":{"Named":"A"}}]],
            "External":[["field",{"Named":"Missing"}]]
        });
        for name in ["A", "B", "External", "Missing"] {
            let size =
                estimate(&[json!({"Named":name})], &records, &json!({}), &json!([])).unwrap();
            assert_eq!((size.signatures, size.named), (0, 0));
            assert!(!size.exceeds_wire_budget(name));
        }
    }
}
