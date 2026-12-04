//! Complete-pipeline measurement identity, not semantic or profitability authority.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

#[derive(Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(untagged)]
enum Name { Units(Vec<u16>), Text(String) }
impl Name {
    fn normalize(&mut self) {if let Self::Text(text)=self {let units=text.encode_utf16().collect();*self=Self::Units(units);}}
    fn is_empty(&self)->bool{match self{Self::Units(v)=>v.is_empty(),Self::Text(v)=>v.is_empty()}}
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Implementation {
    core_sha256: Option<String>,
    cpu_rust_sha256: Option<String>,
    javascript_sha256: Option<String>,
    runtime_host_sha256: Option<String>,
    gpu_implementation_sha256: Option<String>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Port { r#type: Value, count: u64, bytes: u64 }
#[derive(Deserialize, Serialize)]
#[serde(tag="kind", rename_all="snake_case", deny_unknown_fields)]
enum Argument { Constant { index: usize }, Step { index: usize }, Input { name: Name } }
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Step { id: Name, function: String, args: Vec<Argument>, capacity: Option<u64>, result_list: bool, dispatches: u64 }
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Pipeline {
    constants: Vec<Port>, inputs: Vec<(Name,usize)>, steps: Vec<Step>,
    outputs: Vec<usize>, feedback: Vec<(Name,usize)>, iterations: u64,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all="snake_case")]
enum Lifetime { Call, Prepared }
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Request { implementation: Implementation, pipeline: Pipeline, lifetime: Lifetime }

// Sort every object explicitly: a consumer may enable serde_json/preserve_order.
// Arrays retain their meaning. Identifiers use UTF-16 code units so browser-only
// opaque names, including lone surrogates, never enter Rust's UTF-8 JSON parser.
fn canonical(value: &Value, out: &mut Vec<u8>) -> Result<(),String> {
    match value {
        Value::Array(items) => {
            out.push(b'[');for (i,item) in items.iter().enumerate(){if i!=0{out.push(b',');}canonical(item,out)?;}out.push(b']');
        }
        Value::Object(fields) => {
            out.push(b'{');let mut names=fields.keys().collect::<Vec<_>>();names.sort();
            for (i,name) in names.into_iter().enumerate(){if i!=0{out.push(b',');}serde_json::to_writer(&mut *out,name).map_err(|e|e.to_string())?;out.push(b':');canonical(&fields[name],out)?;}out.push(b'}');
        }
        _ => serde_json::to_writer(out,value).map_err(|e|e.to_string())?,
    }
    Ok(())
}

/// Compute features and a compact measurement key in the same Rust/Wasm call.
/// Scope binds exact port shapes and complete wiring/lifecycle. No input values,
/// theorem, candidate eligibility or profitable placement is inferred here.
pub fn context(value: &Value) -> Result<Value,String> {
    let bytes=serde_json::to_vec(value).map_err(|e|e.to_string())?;
    if bytes.len()+b"{\"operation\":\"pipeline-context\",\"request\":}".len()>4_000_000 {
        return Err("pipeline context byte budget".into());
    }
    let mut request:Request=serde_json::from_value(value.clone()).map_err(|e|e.to_string())?;
    let p=&mut request.pipeline;
    if p.steps.is_empty() || p.steps.len()>64 || p.constants.len()>4096 || p.outputs.is_empty()
        || p.iterations==0 || p.iterations>1_000_000 {return Err("invalid pipeline context shape".into());}
    for (name,_) in &mut p.inputs{name.normalize();}
    for (name,_) in &mut p.feedback{name.normalize();}
    for step in &mut p.steps{step.id.normalize();for arg in &mut step.args{if let Argument::Input{name}=arg{name.normalize();}}}
    p.inputs.sort();p.feedback.sort();
    let mut inputs=BTreeSet::new();
    for (name,index) in &p.inputs {
        if *index>=p.constants.len() || !inputs.insert(name) {return Err("invalid pipeline input binding".into());}
    }
    let mut ids=BTreeSet::new();
    for (index,step) in p.steps.iter().enumerate() {
        if step.id.is_empty() || !ids.insert(&step.id) || step.function.is_empty() {return Err("invalid pipeline step identity".into());}
        for arg in &step.args {
            let valid=match arg {Argument::Constant{index}=>*index<p.constants.len(),Argument::Step{index:previous}=>*previous<index,Argument::Input{name}=>inputs.contains(name)};
            if !valid{return Err("invalid pipeline argument binding".into());}
        }
    }
    let mut outputs=BTreeSet::new();
    for index in &p.outputs {if *index>=p.steps.len() || !outputs.insert(index){return Err("invalid pipeline outputs".into());}}
    let mut feedback=BTreeSet::new();
    for (name,index) in &p.feedback {if *index>=p.steps.len() || !inputs.contains(name) || !feedback.insert(name){return Err("invalid pipeline feedback".into());}}
    let mut features=crate::selection::features(&json!({
        "inputs":p.constants.iter().map(|c|json!({"list":c.r#type["kind"]=="list","count":c.count,"bytes":c.bytes})).collect::<Vec<_>>(),
        "outputs":p.outputs.iter().map(|i|p.steps[*i].capacity.unwrap_or(0)).collect::<Vec<_>>(),
        "stages":p.steps.iter().map(|s|json!({"dispatches":s.dispatches})).collect::<Vec<_>>(),
        "iterations":p.iterations,
    }))?;
    let implementation=&request.implementation;
    let identified=[&implementation.core_sha256,&implementation.cpu_rust_sha256,
        &implementation.javascript_sha256,&implementation.runtime_host_sha256,
        &implementation.gpu_implementation_sha256].into_iter().all(|value|
            value.as_deref().is_some_and(|s|s.len()==64 && s.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))));
    if p.outputs.iter().any(|i|p.steps[*i].capacity.is_none()) {
        features.as_object_mut().unwrap().remove("output_capacity_elements");
    }
    // Keep proportional port/step shapes in one measured family. The existing
    // aggregate features recover the common scale; a changed distribution gets
    // a different key even if its aggregate totals coincide. If no aggregate
    // exposes that scale (only hidden list intermediates), bind it exactly.
    fn gcd(mut a:u64,mut b:u64)->u64{while b!=0{let r=a%b;a=b;b=r;}a}
    let mut scale=0;
    for port in &p.constants {if port.r#type["kind"]=="list"{scale=gcd(scale,port.count);scale=gcd(scale,port.bytes);}}
    for step in &p.steps {if step.result_list {if let Some(n)=step.capacity{scale=gcd(scale,n);}}}
    let scale=scale.max(1);
    let observable=p.constants.iter().any(|port|port.r#type["kind"]=="list"&&(port.count>0||port.bytes>0))
        ||p.outputs.iter().any(|i|p.steps[*i].result_list&&p.steps[*i].capacity.is_some_and(|n|n>0));
    let bound_scale=if observable{None}else{Some(scale)};
    for port in &mut p.constants {if port.r#type["kind"]=="list"{port.count/=scale;port.bytes/=scale;}}
    for step in &mut p.steps {if step.result_list{step.capacity=step.capacity.map(|n|n/scale);}}
    p.iterations=1; // The measured horizon remains a required feature domain.
    let scope=if identified {
        let mut bytes=Vec::new();canonical(&json!({"request":request,"unobserved_scale":bound_scale}),&mut bytes)?;
        json!(format!("ink-complete-pipeline-v1:{:x}",Sha256::digest(bytes)))
    }else{Value::Null};
    let required_domains=features.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    Ok(json!({"scope":scope,"boundary":"captured-owned","features":features,"required_domains":required_domains}))
}
