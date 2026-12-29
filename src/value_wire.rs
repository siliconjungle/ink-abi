//! Bounded, schema-bound portable values. Networking is deliberately external.
//! The descriptor and codecs are operationally trusted, not proof certificates.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
pub const FORMAT: &str = "ink-value-wire-v1";
pub const MAGIC: &[u8; 8] = b"INKVAL\0\x01";
// Keep these helpers self-contained: this file is also embedded verbatim in
// generated native applications without a dependency on the compiler or ABI.
pub(crate) fn f64_bits(value:&Value)->Result<u64,String>{
    if let Some(n)=value.as_f64(){
        return if n.is_finite(){Ok(n.to_bits())}else{Err("non-finite f64 needs F64Bits".into())};
    }
    let o=value.as_object().ok_or("expected finite f64 or F64Bits")?;
    if o.len()!=1{return Err("invalid F64Bits fields".into());}
    let text=o.get("F64Bits").and_then(Value::as_str).ok_or("F64Bits needs an unsigned decimal string")?;
    if text.is_empty()||text.len()>20||text.len()>1&&text.starts_with('0')||!text.bytes().all(|c|c.is_ascii_digit()){
        return Err("invalid F64Bits decimal string".into());
    }
    text.parse().map_err(|_|"F64Bits outside u64 range".into())
}
pub(crate) fn f64_raw(bits:u64)->Value{json!({"F64Bits":bits.to_string()})}
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub bytes: usize,
    pub nodes: usize,
    pub depth: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            bytes: 16 * 1024 * 1024,
            nodes: 1_000_000,
            depth: 128,
        }
    }
}
impl Limits {
    pub fn checked(self) -> Result<Self, String> {
        let max = Self::default();
        if self.bytes > max.bytes || self.nodes > max.nodes || self.depth > max.depth {
            return Err("wire hard resource limit".into());
        }
        Ok(self)
    }
}
#[derive(Clone, Debug)]
pub struct Schema {
    root: Value,
    named: BTreeMap<String, Value>,
    identity: [u8; 32],
}
pub(crate) const MAX_SCHEMA_NODES: usize = 100_000;
impl Schema {
    // Validate against the caller's table and remember exactly the named
    // references reached by the same traversal. No independent graph walk.
    fn checked_names(
        root: &Value,
        named: &BTreeMap<String, Value>,
    ) -> Result<BTreeSet<String>, String> {
        fn check(
            t: &Value,
            named: &BTreeMap<String, Value>,
            used: &mut BTreeSet<String>,
            depth: usize,
            budget: &mut usize,
        ) -> Result<(), String> {
            if depth > 64 || *budget == 0 {
                return Err("wire descriptor limit".into());
            }
            *budget -= 1;
            let obj = t.as_object().ok_or("invalid wire descriptor")?;
            let kind = t["kind"].as_str().ok_or("missing wire kind")?;
            let keys: &[&str] = match kind {
                "u32" | "u64" | "i32" | "f32" | "f64" | "bool" | "unit" | "string" | "int" => &["kind"],
                "id" | "ref" => &["kind", "name"],
                "enum" => &["kind", "name", "variants"],
                "record" => &["kind", "name", "fields"],
                "list" | "option" => &["kind", "element"],
                "vector" => &["kind", "element", "size"],
                "result" => &["kind", "ok", "error"],
                _ => return Err("unsupported wire descriptor".into()),
            };
            if obj.len() != keys.len() || keys.iter().any(|k| !obj.contains_key(*k)) {
                return Err("invalid wire descriptor fields".into());
            }
            match kind {
                "id" | "ref" | "enum" | "record" => {
                    t["name"].as_str().ok_or("missing descriptor name")?;
                }
                _ => {}
            }
            match kind {
                "ref" => {
                    let n = t["name"].as_str().unwrap();
                    if used.insert(n.into()) {
                        let d = named.get(n).ok_or("unresolved wire reference")?;
                        if d["kind"] != "record" || d["name"] != n {
                            return Err("invalid named wire reference".into());
                        }
                        check(d, named, used, depth + 1, budget)?;
                    }
                }
                "record" => {
                    let mut seen = BTreeSet::new();
                    for f in t["fields"].as_array().ok_or("missing descriptor fields")? {
                        if f.as_object().is_none_or(|o| o.len() != 2)
                            || !seen.insert(f["name"].as_str().ok_or("invalid field name")?)
                        {
                            return Err("invalid or duplicate wire field".into());
                        }
                        check(&f["type"], named, used, depth + 1, budget)?;
                    }
                }
                "enum" => {
                    let variants = t["variants"].as_array().ok_or("missing variants")?;
                    let mut seen = BTreeSet::new();
                    if variants.is_empty() || variants.len() > 64 {
                        return Err("wire enum limit".into());
                    }
                    for v in variants {
                        if !seen.insert(v.as_str().ok_or("invalid variant")?) {
                            return Err("duplicate variant".into());
                        }
                    }
                }
                "vector" => {
                    if t["size"].as_u64().is_none_or(|n| n == 0 || n > 64) {
                        return Err("invalid vector size".into());
                    }
                    check(&t["element"], named, used, depth + 1, budget)?;
                }
                "list" | "option" => check(&t["element"], named, used, depth + 1, budget)?,
                "result" => {
                    check(&t["ok"], named, used, depth + 1, budget)?;
                    check(&t["error"], named, used, depth + 1, budget)?;
                }
                _ => {}
            }
            Ok(())
        }
        let mut used = BTreeSet::new();
        let mut budget = MAX_SCHEMA_NODES;
        check(root, named, &mut used, 0, &mut budget)?;
        Ok(used)
    }

    /// Check whether this source shape can use the binary codec. Does not
    /// construct a schema, authenticate a descriptor or validate any value.
    pub fn check_shape(root: &Value, named: &BTreeMap<String, Value>) -> Result<(), String> {
        Self::checked_names(root, named).map(|_| ())
    }

    /// Contract builders already need the serialized descriptor. Keep
    /// its checked tree in place and reuse the encoder across signatures.
    pub(crate) fn describe_from_table(
        root: Value,
        named: &BTreeMap<String, Value>,
        scratch: &mut Vec<u8>,
    ) -> Result<Value, String> {
        let used = Self::checked_names(&root, named)?;
        let records = used
            .into_iter()
            .map(|name| {
                let record = named[&name].clone();
                (name, record)
            })
            .collect();
        let mut envelope = Self::envelope(root, records);
        let identity = Self::fingerprint(&envelope, scratch)?;
        envelope["identity"] = Value::String(Self::hex(&identity));
        Ok(envelope)
    }

    fn fingerprint(envelope: &Value, scratch: &mut Vec<u8>) -> Result<[u8; 32], String> {
        scratch.clear();
        serde_json::to_writer(&mut *scratch, envelope).map_err(|e| e.to_string())?;
        Ok(Sha256::digest(scratch.as_slice()).into())
    }

    pub fn new(root: Value, named: BTreeMap<String, Value>) -> Result<Self, String> {
        let used = Self::checked_names(&root, &named)?;
        let named = named
            .into_iter()
            .filter(|(k, _)| used.contains(k))
            .collect::<BTreeMap<_, _>>();
        // Serialize the checked children directly instead of turning the
        // complete tree back into Value with json! before encoding it.
        let mut envelope = Self::envelope(root, named);
        let identity = Self::fingerprint(&envelope, &mut Vec::with_capacity(128))?;
        let root = envelope["root"].take();
        let Value::Object(records) = envelope["named"].take() else { unreachable!() };
        Ok(Self {
            root,
            named: records.into_iter().collect(),
            identity,
        })
    }
    fn envelope(root: Value, named: BTreeMap<String, Value>) -> Value {
        // Insert the keys in the original order for ordered JSON maps too.
        let mut value = json!({"format": FORMAT, "root": null, "named": null});
        value["root"] = root;
        value["named"] = Value::Object(named.into_iter().collect());
        value
    }
    pub fn root(&self) -> &Value {
        &self.root
    }
    pub fn named(&self) -> &BTreeMap<String, Value> {
        &self.named
    }
    fn hex(bytes: &[u8; 32]) -> String {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        let mut text = String::with_capacity(2 * bytes.len());
        for &byte in bytes {
            text.push(DIGITS[(byte >> 4) as usize] as char);
            text.push(DIGITS[(byte & 15) as usize] as char);
        }
        text
    }
    pub fn identity(&self) -> String {
        Self::hex(&self.identity)
    }
    pub fn descriptor(&self) -> Value {
        self.clone().into_descriptor()
    }
    pub(crate) fn into_descriptor(self) -> Value {
        let identity = self.identity();
        let mut value = Self::envelope(self.root, self.named);
        value["identity"] = Value::String(identity);
        value
    }
    pub fn from_descriptor(v: &Value) -> Result<Self, String> {
        if v["format"] != FORMAT || v.as_object().is_none_or(|o| o.len() != 4) {
            return Err("invalid wire schema envelope".into());
        }
        let s = Self::new(
            v["root"].clone(),
            serde_json::from_value(v["named"].clone()).map_err(|e| e.to_string())?,
        )?;
        if v["identity"] != s.identity() {
            return Err("wire schema identity mismatch".into());
        }
        Ok(s)
    }
    pub(crate) fn resolve<'a>(&'a self, mut t: &'a Value) -> Result<&'a Value, String> {
        for _ in 0..64 {
            if t["kind"] != "ref" {
                return Ok(t);
            }
            t = self
                .named
                .get(t["name"].as_str().ok_or("wire reference name")?)
                .ok_or("wire reference")?;
        }
        Err("wire reference cycle".into())
    }
    pub fn encode(&self, value: &Value, limits: Limits) -> Result<Vec<u8>, String> {
        let limits = limits.checked()?;
        if limits.bytes < 44 {
            return Err("wire byte limit".into());
        }
        let mut out = Vec::new();
        out.extend(MAGIC);
        out.extend(self.identity);
        encode(
            self,
            &self.root,
            value,
            &mut out,
            &mut limits.nodes.clone(),
            0,
            limits,
        )?;
        // Encoding validation is also a check on public numeric/string carriers.
        self.validate(&out, limits)?;
        Ok(out)
    }
    pub fn validate<'a>(
        &'a self,
        bytes: &'a [u8],
        limits: Limits,
    ) -> Result<Validated<'a>, String> {
        let limits = limits.checked()?;
        if bytes.len() > limits.bytes || bytes.len() < 44 {
            return Err("wire byte limit or truncated header".into());
        }
        if &bytes[..8] != MAGIC || bytes[8..40] != self.identity {
            return Err("wire format or schema mismatch".into());
        }
        let mut pos = 40;
        walk(
            self,
            &self.root,
            bytes,
            &mut pos,
            &mut limits.nodes.clone(),
            0,
            limits,
            false,
        )?;
        if pos != bytes.len() {
            return Err("trailing wire bytes".into());
        }
        Ok(Validated {
            schema: self,
            ty: &self.root,
            bytes: &bytes[40..],
            limits,
        })
    }
    pub fn decode(&self, bytes: &[u8], limits: Limits) -> Result<Value, String> {
        self.validate(bytes, limits)?.materialize()
    }
    /// Emit frames directly from a native value or a streaming input adapter.
    /// Final validation binds the emitted shape to this exact schema.
    pub fn encode_with(
        &self,
        limits: Limits,
        emit: impl FnOnce(&mut Encoder) -> Result<(), String>,
    ) -> Result<Vec<u8>, String> {
        let mut writer = Encoder::new(limits)?;
        writer.bytes(MAGIC)?;
        writer.bytes(&self.identity)?;
        emit(&mut writer)?;
        self.validate(&writer.out, limits)?;
        Ok(writer.out)
    }
}

/// Bounded forward frame writer, shared by native and streaming codecs.
/// It carries resource accounting; only Schema::encode_with authenticates types.
pub struct Encoder {
    out: Vec<u8>,
    limits: Limits,
    remaining: usize,
    depth: usize,
}
impl Encoder {
    fn new(limits: Limits) -> Result<Self, String> {
        let limits = limits.checked()?;
        Ok(Self {
            out: Vec::new(),
            remaining: limits.nodes,
            depth: 0,
            limits,
        })
    }
    pub fn position(&self) -> usize {
        self.out.len()
    }
    pub fn bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() > self.limits.bytes.saturating_sub(self.out.len()) {
            return Err("wire byte limit".into());
        }
        self.out.extend_from_slice(bytes);
        Ok(())
    }
    pub fn word(&mut self, value: u32) -> Result<(), String> {
        self.bytes(&value.to_le_bytes())
    }
    pub fn patch_word(&mut self, at: usize, value: u32) -> Result<(), String> {
        let end = at.checked_add(4).ok_or("wire offset overflow")?;
        self.out
            .get_mut(at..end)
            .ok_or("wire patch offset")?
            .copy_from_slice(&value.to_le_bytes());
        Ok(())
    }
    pub fn frame(
        &mut self,
        emit: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        count(&mut self.remaining, self.depth, self.limits)?;
        let at = self.position();
        self.word(0)?;
        self.depth += 1;
        let result = emit(self);
        self.depth -= 1;
        result?;
        let length = u32::try_from(self.position() - at - 4).map_err(|_| "wire frame overflow")?;
        self.patch_word(at, length)
    }
    /// One frame per value, each holding a fixed-width scalar: the same bytes
    /// and the same first error as calling `frame` once per value, with one
    /// resource check.
    pub fn scalars<const W: usize>(
        &mut self,
        values: impl ExactSizeIterator<Item = [u8; W]>,
    ) -> Result<(), String> {
        let n = values.len();
        if n == 0 {
            return Ok(());
        }
        if self.depth > self.limits.depth {
            return Err("wire node or depth limit".into());
        }
        let fit = self.limits.bytes.saturating_sub(self.out.len()) / (4 + W);
        if n > self.remaining || n > fit {
            // Frame by frame, element `remaining` fails its node check before
            // element `fit` fails its byte check.
            return Err(if self.remaining <= fit { "wire node or depth limit" } else { "wire byte limit" }.into());
        }
        self.remaining -= n;
        self.out.reserve(n * (4 + W));
        let header = (W as u32).to_le_bytes();
        for value in values {
            self.out.extend_from_slice(&header);
            self.out.extend_from_slice(&value);
        }
        Ok(())
    }
    /// Reorder a contiguous suffix using a checked permutation of its spans.
    /// Already ordered fields incur no copy. This supports unordered text records.
    pub fn reorder(&mut self, start: usize, spans: &[(usize, usize)]) -> Result<(), String> {
        let mut sorted = spans.to_vec();
        sorted.sort_unstable();
        let mut at = start;
        for &(a, b) in &sorted {
            if a != at || b < a {
                return Err("wire span permutation".into());
            }
            at = b;
        }
        if start > self.out.len() || at != self.out.len() {
            return Err("wire span permutation".into());
        }
        if sorted == spans {
            return Ok(());
        }
        let mut ordered = Vec::with_capacity(self.out.len() - start);
        for &(a, b) in spans {
            ordered.extend_from_slice(self.out.get(a..b).ok_or("wire span offset")?);
        }
        self.out[start..].copy_from_slice(&ordered);
        Ok(())
    }
}
fn count(budget: &mut usize, depth: usize, limits: Limits) -> Result<(), String> {
    if *budget == 0 || depth > limits.depth {
        return Err("wire node or depth limit".into());
    }
    *budget -= 1;
    Ok(())
}
fn decimal(s: &str) -> bool {
    let b = s.strip_prefix('-').unwrap_or(s);
    !b.is_empty()
        && b.bytes().all(|b| b.is_ascii_digit())
        && (b == "0" || !b.starts_with('0'))
        && s != "-0"
}
fn tag<'a>(v: &'a Value, n: &str) -> Result<&'a Value, String> {
    if v.as_object().is_some_and(|o| o.len() == 1) {
        v.get(n).ok_or("invalid wire value tag".into())
    } else {
        Err("invalid wire value tag".into())
    }
}
fn encode(
    s: &Schema,
    t: &Value,
    v: &Value,
    out: &mut Vec<u8>,
    budget: &mut usize,
    d: usize,
    limits: Limits,
) -> Result<(), String> {
    count(budget, d, limits)?;
    let t = s.resolve(t)?;
    let at = out.len();
    out.extend([0; 4]);
    let error = || "invalid value for wire schema".to_string();
    match t["kind"].as_str().ok_or_else(error)? {
        "unit" => {
            if !v.is_null() {
                return Err(error());
            }
        }
        "bool" => out.push(u8::from(v.as_bool().ok_or_else(error)?)),
        "u32" => out.extend(
            u32::try_from(v.as_u64().ok_or_else(error)?)
                .map_err(|_| error())?
                .to_le_bytes(),
        ),
        "i32" => out.extend(
            i32::try_from(v.as_i64().ok_or_else(error)?)
                .map_err(|_| error())?
                .to_le_bytes(),
        ),
        "u64" => {
            let n = if let Some(n) = v.as_u64() {
                n
            } else {
                let text = v.as_str().ok_or_else(error)?;
                if !decimal(text) || text.starts_with('-') {
                    return Err(error());
                }
                text.parse::<u64>().map_err(|_| error())?
            };
            out.extend(n.to_le_bytes());
        }
        "f64" => out.extend(f64_bits(v)?.to_le_bytes()),
        "f32" => {
            let bits = if let Some(n) = v.as_f64() {
                let f = n as f32;
                if !f.is_finite() {
                    return Err(error());
                }
                f.to_bits()
            } else {
                u32::try_from(tag(v, "F32Bits")?.as_u64().ok_or_else(error)?)
                    .map_err(|_| error())?
            };
            out.extend(bits.to_le_bytes());
        }
        "string" | "int" | "id" | "enum" => {
            let text = if t["kind"] == "int" {
                tag(v, "Int")?.as_str().ok_or_else(error)?
            } else {
                v.as_str().ok_or_else(error)?
            };
            if text.len() > limits.bytes.saturating_sub(out.len()) {
                return Err("wire byte limit".into());
            }
            if t["kind"] == "int" && !decimal(text) {
                return Err(error());
            }
            if t["kind"] == "enum" && !t["variants"].as_array().unwrap().contains(v) {
                return Err(error());
            }
            if t["kind"] == "id"
                && (text.len() != 32
                    || !text
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()))
            {
                return Err(error());
            }
            out.extend(text.as_bytes());
        }
        "list" | "vector" => {
            let xs = v.as_array().ok_or_else(error)?;
            if xs.len() > *budget
                || t["kind"] == "vector" && Some(xs.len() as u64) != t["size"].as_u64()
            {
                return Err(error());
            }
            out.extend(u32::try_from(xs.len()).map_err(|_| error())?.to_le_bytes());
            for x in xs {
                encode(s, &t["element"], x, out, budget, d + 1, limits)?;
            }
        }
        "record" => {
            let o = v.as_object().ok_or_else(error)?;
            let fs = t["fields"].as_array().unwrap();
            if o.len() != fs.len() {
                return Err(error());
            }
            for f in fs {
                encode(
                    s,
                    &f["type"],
                    o.get(f["name"].as_str().unwrap()).ok_or_else(error)?,
                    out,
                    budget,
                    d + 1,
                    limits,
                )?;
            }
        }
        "option" => {
            if let Ok(x) = tag(v, "Some") {
                out.push(1);
                encode(s, &t["element"], x, out, budget, d + 1, limits)?;
            } else {
                if !tag(v, "None")?.is_null() {
                    return Err(error());
                }
                out.push(0);
            }
        }
        "result" => {
            if let Ok(x) = tag(v, "Ok") {
                out.push(0);
                encode(s, &t["ok"], x, out, budget, d + 1, limits)?;
            } else {
                out.push(1);
                encode(s, &t["error"], tag(v, "Err")?, out, budget, d + 1, limits)?;
            }
        }
        _ => return Err(error()),
    }
    if out.len() > limits.bytes {
        return Err("wire byte limit".into());
    }
    let len = u32::try_from(out.len() - at - 4).map_err(|_| "wire frame overflow")?;
    out[at..at + 4].copy_from_slice(&len.to_le_bytes());
    Ok(())
}
fn u32_at(bytes: &[u8], pos: usize) -> Result<u32, String> {
    Ok(u32::from_le_bytes(
        bytes
            .get(pos..pos.checked_add(4).ok_or("wire offset overflow")?)
            .ok_or("truncated wire length")?
            .try_into()
            .unwrap(),
    ))
}
fn frame(bytes: &[u8], pos: usize) -> Result<(usize, usize), String> {
    let start = pos.checked_add(4).ok_or("wire offset overflow")?;
    let end = start
        .checked_add(u32_at(bytes, pos)? as usize)
        .ok_or("wire length overflow")?;
    if end > bytes.len() {
        return Err("truncated wire frame".into());
    }
    Ok((start, end))
}
pub(crate) fn walk(
    s: &Schema,
    t: &Value,
    bytes: &[u8],
    pos: &mut usize,
    budget: &mut usize,
    d: usize,
    limits: Limits,
    materialize: bool,
) -> Result<Option<Value>, String> {
    count(budget, d, limits)?;
    let t = s.resolve(t)?;
    let (start, end) = frame(bytes, *pos)?;
    *pos = end;
    let body = &bytes[start..end];
    let mut p = 0;
    let error = || "malformed wire value".to_string();
    let value = match t["kind"].as_str().ok_or_else(error)? {
        "unit" => {
            if !body.is_empty() {
                return Err(error());
            }
            Value::Null
        }
        "bool" => {
            if body.len() != 1 || body[0] > 1 {
                return Err(error());
            }
            Value::Bool(body[0] == 1)
        }
        "u32" | "i32" | "f32" => {
            if body.len() != 4 {
                return Err(error());
            }
            let bits = u32_at(body, 0)?;
            match t["kind"].as_str().unwrap() {
                "u32" => json!(bits),
                "i32" => json!(bits as i32),
                _ => {
                    if materialize {
                        json!({"F32Bits":bits})
                    } else {
                        Value::Null
                    }
                }
            }
        }
        "f64" => {
            if body.len()!=8{return Err(error());}
            if materialize{f64_raw(u64::from_le_bytes(body.try_into().unwrap()))}else{Value::Null}
        }
        "u64" => {
            if body.len() != 8 {
                return Err(error());
            }
            json!(u64::from_le_bytes(body.try_into().unwrap()))
        }
        "string" | "int" | "id" | "enum" => {
            let text = std::str::from_utf8(body).map_err(|_| error())?;
            if t["kind"] == "int" && !decimal(text)
                || t["kind"] == "enum"
                    && !t["variants"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|v| v.as_str() == Some(text))
                || t["kind"] == "id"
                    && (text.len() != 32
                        || !text
                            .bytes()
                            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()))
            {
                return Err(error());
            }
            if materialize {
                if t["kind"] == "int" {
                    json!({"Int":text})
                } else {
                    json!(text)
                }
            } else {
                Value::Null
            }
        }
        "list" | "vector" => {
            let n = u32_at(body, 0)? as usize;
            p = 4;
            if n > *budget
                || n > body.len().saturating_sub(4) / 4
                || t["kind"] == "vector" && Some(n as u64) != t["size"].as_u64()
            {
                return Err(error());
            }
            if !materialize {
                let element = s.resolve(&t["element"])?;
                let width = match element["kind"].as_str() {
                    Some("unit") => Some(0),
                    Some("bool") => Some(1),
                    Some("u32" | "i32" | "f32") => Some(4),
                    Some("u64" | "f64") => Some(8),
                    _ => None,
                };
                if let Some(width) = width {
                    // Fixed-width scalars: the checks walking each element
                    // frame makes, in one loop. n <= budget was checked, so
                    // only the depth of the first element can fail `count`.
                    if n > 0 && d + 1 > limits.depth {
                        return Err("wire node or depth limit".into());
                    }
                    *budget -= n;
                    for _ in 0..n {
                        let (start, end) = frame(body, p)?;
                        if end - start != width || width == 1 && body[start] > 1 {
                            return Err(error());
                        }
                        p = end;
                    }
                    if p != body.len() {
                        return Err(error());
                    }
                    return Ok(None);
                }
            }
            let mut xs = vec![];
            for _ in 0..n {
                if let Some(x) = walk(
                    s,
                    &t["element"],
                    body,
                    &mut p,
                    budget,
                    d + 1,
                    limits,
                    materialize,
                )? {
                    xs.push(x);
                }
            }
            if p != body.len() {
                return Err(error());
            }
            Value::Array(xs)
        }
        "record" => {
            let mut fields = serde_json::Map::new();
            for f in t["fields"].as_array().unwrap() {
                if let Some(x) = walk(
                    s,
                    &f["type"],
                    body,
                    &mut p,
                    budget,
                    d + 1,
                    limits,
                    materialize,
                )? {
                    fields.insert(f["name"].as_str().unwrap().into(), x);
                }
            }
            if p != body.len() {
                return Err(error());
            }
            Value::Object(fields)
        }
        "option" | "result" => {
            let b = *body.first().ok_or_else(error)?;
            if b > 1 {
                return Err(error());
            }
            p = 1;
            if t["kind"] == "option" && b == 0 {
                if body.len() != 1 {
                    return Err(error());
                }
                if materialize {
                    json!({"None":null})
                } else {
                    Value::Null
                }
            } else {
                let (tag, child) = if t["kind"] == "option" {
                    ("Some", &t["element"])
                } else if b == 0 {
                    ("Ok", &t["ok"])
                } else {
                    ("Err", &t["error"])
                };
                let x = walk(s, child, body, &mut p, budget, d + 1, limits, materialize)?;
                if p != body.len() {
                    return Err(error());
                }
                if let Some(x) = x {
                    json!({tag:x})
                } else {
                    Value::Null
                }
            }
        }
        _ => return Err(error()),
    };
    Ok(materialize.then_some(value))
}
/// Borrowed access to already structurally validated bytes. Rust borrowing
/// prevents mutation while this validation witness exists. No JSON tree is built.
#[derive(Clone, Copy)]
pub struct Validated<'a> {
    schema: &'a Schema,
    ty: &'a Value,
    bytes: &'a [u8],
    limits: Limits,
}
impl<'a> Validated<'a> {
    pub fn descriptor(&self) -> Result<&'a Value, String> {
        self.schema.resolve(self.ty)
    }
    pub fn limits(&self) -> Limits {
        self.limits
    }
    pub fn kind(&self) -> Result<&'a str, String> {
        self.schema.resolve(self.ty)?["kind"]
            .as_str()
            .ok_or("wire kind".into())
    }
    pub fn require_kind(&self, kind: &str) -> Result<(), String> {
        if self.kind()? == kind {
            Ok(())
        } else {
            Err("wire native type mismatch".into())
        }
    }
    pub fn require_name(&self, name: &str) -> Result<(), String> {
        if self.schema.resolve(self.ty)?["name"] == name {
            Ok(())
        } else {
            Err("wire nominal type mismatch".into())
        }
    }
    /// A validated list or vector of `kind` scalars `width` bytes wide: its
    /// length and its element frames, each a 4-byte length then the value.
    /// Validation checked every frame, so value i starts at
    /// `i * (4 + width) + 4`. Same errors as reading the items one by one.
    pub fn scalar_items(&self, kind: &str, width: usize) -> Result<(usize, &'a [u8]), String> {
        let t = self.schema.resolve(self.ty)?;
        if t["kind"] != "list" && t["kind"] != "vector" {
            return Err("wire view is not a sequence".into());
        }
        let (a, b) = frame(self.bytes, 0)?;
        let body = &self.bytes[a..b];
        let n = u32_at(body, 0)? as usize;
        if n > 0 && self.schema.resolve(&t["element"])?["kind"] != kind {
            return Err("wire native type mismatch".into());
        }
        let items = &body[4..];
        if items.len() != n.checked_mul(4 + width).ok_or("wire length overflow")? {
            return Err("malformed wire value".into());
        }
        Ok((n, items))
    }
    /// Scalar bytes or a container body; safe to borrow for the witness lifetime.
    pub fn body(&self) -> Result<&'a [u8], String> {
        let (a, b) = frame(self.bytes, 0)?;
        Ok(&self.bytes[a..b])
    }
    pub fn fields(&self) -> Result<Fields<'a>, String> {
        self.require_kind("record")?;
        let t = self.schema.resolve(self.ty)?;
        Ok(Fields {
            parent: *self,
            fields: t["fields"].as_array().unwrap().iter(),
            body: self.body()?,
            position: 0,
        })
    }
    pub fn payload(&self) -> &'a [u8] {
        self.bytes
    }
    pub fn materialize(&self) -> Result<Value, String> {
        let mut p = 0;
        walk(
            self.schema,
            self.ty,
            self.bytes,
            &mut p,
            &mut self.limits.nodes.clone(),
            0,
            self.limits,
            true,
        )?
        .ok_or("wire decode".into())
    }
    pub fn field(&self, name: &str) -> Result<Option<Self>, String> {
        let t = self.schema.resolve(self.ty)?;
        if t["kind"] != "record" {
            return Err("wire view is not a record".into());
        }
        let (start, end) = frame(self.bytes, 0)?;
        let body = &self.bytes[start..end];
        let mut p = 0;
        for f in t["fields"].as_array().unwrap() {
            let (_, next) = frame(body, p)?;
            if f["name"] == name {
                return Ok(Some(Self {
                    schema: self.schema,
                    ty: &f["type"],
                    bytes: &body[p..next],
                    limits: self.limits,
                }));
            }
            p = next;
        }
        Ok(None)
    }
    pub fn at(&self, index: usize) -> Result<Option<Self>, String> {
        let t = self.schema.resolve(self.ty)?;
        if t["kind"] != "list" && t["kind"] != "vector" {
            return Err("wire view is not a sequence".into());
        }
        let (start, end) = frame(self.bytes, 0)?;
        let body = &self.bytes[start..end];
        let n = u32_at(body, 0)? as usize;
        if index >= n {
            return Ok(None);
        }
        let mut p = 4;
        for i in 0..n {
            let (_, next) = frame(body, p)?;
            if i == index {
                return Ok(Some(Self {
                    schema: self.schema,
                    ty: &t["element"],
                    bytes: &body[p..next],
                    limits: self.limits,
                }));
            }
            p = next;
        }
        Ok(None)
    }
}

impl<'a> Validated<'a> {
    pub fn text(&self) -> Result<&'a str, String> {
        let t = self.schema.resolve(self.ty)?;
        if !["string", "int", "id", "enum"].contains(&t["kind"].as_str().unwrap_or("")) {
            return Err("wire view is not text".into());
        }
        let (a, b) = frame(self.bytes, 0)?;
        std::str::from_utf8(&self.bytes[a..b]).map_err(|e| e.to_string())
    }
    pub fn len(&self) -> Result<usize, String> {
        let t = self.schema.resolve(self.ty)?;
        if t["kind"] != "list" && t["kind"] != "vector" {
            return Err("wire view is not a sequence".into());
        }
        let (a, _) = frame(self.bytes, 0)?;
        Ok(u32_at(self.bytes, a)? as usize)
    }
    pub fn is_empty(&self) -> Result<bool, String> {
        Ok(self.len()? == 0)
    }
    pub fn variant(&self) -> Result<(bool, Option<Self>), String> {
        let t = self.schema.resolve(self.ty)?;
        if t["kind"] != "option" && t["kind"] != "result" {
            return Err("wire view is not a sum".into());
        }
        let (a, b) = frame(self.bytes, 0)?;
        let tag = self.bytes[a] == 1;
        if t["kind"] == "option" && !tag {
            return Ok((false, None));
        }
        let ty = if t["kind"] == "option" {
            &t["element"]
        } else if tag {
            &t["error"]
        } else {
            &t["ok"]
        };
        Ok((
            tag,
            Some(Self {
                schema: self.schema,
                ty,
                bytes: &self.bytes[a + 1..b],
                limits: self.limits,
            }),
        ))
    }
}

/// A single forward traversal over a validated sequence, without repeated scans.
pub struct Items<'a> {
    schema: &'a Schema,
    ty: &'a Value,
    body: &'a [u8],
    position: usize,
    left: usize,
    limits: Limits,
}
impl<'a> Iterator for Items<'a> {
    type Item = Result<Validated<'a>, String>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.left == 0 {
            return None;
        }
        self.left -= 1;
        let at = self.position;
        Some(frame(self.body, at).map(|(_, end)| {
            self.position = end;
            Validated {
                schema: self.schema,
                ty: self.ty,
                bytes: &self.body[at..end],
                limits: self.limits,
            }
        }))
    }
}
impl<'a> Validated<'a> {
    pub fn items(&self) -> Result<Items<'a>, String> {
        let t = self.schema.resolve(self.ty)?;
        if t["kind"] != "list" && t["kind"] != "vector" {
            return Err("wire view is not a sequence".into());
        }
        let (a, b) = frame(self.bytes, 0)?;
        let body = &self.bytes[a..b];
        Ok(Items {
            schema: self.schema,
            ty: &t["element"],
            body,
            position: 4,
            left: u32_at(body, 0)? as usize,
            limits: self.limits,
        })
    }
}

/// Declaration-order record traversal without repeated name scans.
pub struct Fields<'a> {
    parent: Validated<'a>,
    fields: std::slice::Iter<'a, Value>,
    body: &'a [u8],
    position: usize,
}
impl<'a> Iterator for Fields<'a> {
    type Item = Result<Validated<'a>, String>;
    fn next(&mut self) -> Option<Self::Item> {
        let f = self.fields.next()?;
        let at = self.position;
        Some(frame(self.body, at).map(|(_, end)| {
            self.position = end;
            Validated {
                schema: self.parent.schema,
                ty: &f["type"],
                bytes: &self.body[at..end],
                limits: self.parent.limits,
            }
        }))
    }
}

/// Optional O(1) sequence access. Construction is a single scan; offsets are u32
/// because the authenticated wire is bounded to 16 MiB. The witness borrows it.
pub struct SequenceIndex<'a> {
    parent: Validated<'a>,
    offsets: Vec<u32>,
}
impl<'a> SequenceIndex<'a> {
    pub fn len(&self) -> usize {
        self.offsets.len()
    }
    pub fn is_empty(&self) -> bool {
        self.offsets.is_empty()
    }
    pub fn retained_bytes(&self) -> usize {
        self.offsets.capacity() * std::mem::size_of::<u32>()
    }
    pub fn at(&self, index: usize) -> Result<Option<Validated<'a>>, String> {
        let Some(&at) = self.offsets.get(index) else {
            return Ok(None);
        };
        let t = self.parent.schema.resolve(self.parent.ty)?;
        let body = self.parent.body()?;
        let (_, end) = frame(body, at as usize)?;
        Ok(Some(Validated {
            schema: self.parent.schema,
            ty: &t["element"],
            bytes: &body[at as usize..end],
            limits: self.parent.limits,
        }))
    }
}
impl<'a> Validated<'a> {
    pub fn index(&self) -> Result<SequenceIndex<'a>, String> {
        let items = self.items()?;
        let mut offsets = Vec::with_capacity(items.left);
        let mut at = 4usize;
        for item in items {
            let item = item?;
            offsets.push(u32::try_from(at).map_err(|_| "wire index offset")?);
            at += item.bytes.len();
        }
        Ok(SequenceIndex {
            parent: *self,
            offsets,
        })
    }
}
