use serde_json::{json,Value};
fn base()->Value {json!({"implementation":{"core_sha256":"c".repeat(64),"cpu_rust_sha256":"d".repeat(64),"javascript_sha256":"e".repeat(64),"runtime_host_sha256":"f".repeat(64),"gpu_implementation_sha256":"a".repeat(64)},"lifetime":"call","pipeline":{"constants":[{"type":{"kind":"list","element":{"kind":"u32"}},"count":2,"bytes":8},{"type":{"kind":"list","element":{"kind":"u32"}},"count":2,"bytes":8}],"inputs":[[[114,111,119,115],0]],"steps":[{"id":[97],"function":"double","args":[{"kind":"input","name":[114,111,119,115]}],"capacity":2,"result_list":true,"dispatches":1},{"id":[98],"function":"double","args":[{"kind":"step","index":0}],"capacity":2,"result_list":true,"dispatches":1}],"outputs":[1],"feedback":[],"iterations":1}})}
fn context(v:&Value)->Value{ink_abi::pipeline_context::context(v).unwrap()}
fn mutations()->Vec<Value>{
 let original=base();let mut values=vec![];
 for (path,value) in [("/pipeline/steps/1/args/0",json!({"kind":"constant","index":1})),("/pipeline/inputs/0/1",json!(1)),("/pipeline/outputs/0",json!(0)),("/pipeline/steps/0/id",json!([0xd800])),("/lifetime",json!("prepared")),("/pipeline/steps/0/capacity",json!(1)),("/implementation/runtime_host_sha256",json!("changed")),("/implementation/gpu_implementation_sha256",json!("b".repeat(64)))] {
  let mut v=original.clone();*v.pointer_mut(path).unwrap()=value;values.push(v);
 }
 values
}
#[test]
fn complete_wiring_shape_lifetime_and_implementation_prevent_price_reuse(){
 let original=base();let before=context(&original);let variants=mutations();
 let domains=before["features"].as_object().unwrap().iter().map(|(key,value)|(key.clone(),json!([value,value]))).collect::<serde_json::Map<_,_>>();
 let profile=json!({"schema":1,"target_key":"device","models":{before["scope"].as_str().unwrap():{"boundary":"captured-owned","domains":domains,"backends":{"cpu":{"intercept_ns":100,"terms":{}},"gpu":{"intercept_ns":1,"terms":{}}}}}});
 let options=json!({"target_key":"device","cost_profile":profile});
 assert_eq!(ink_abi::selection::decide(&options,&before,&["cpu".into(),"gpu".into()]).unwrap()["backend"],"gpu");
 for variant in variants {
  let after=context(&variant);assert_ne!(before["scope"],after["scope"]);assert_eq!(before["features"],after["features"]);
  assert_eq!(ink_abi::selection::decide(&options,&after,&["cpu".into(),"gpu".into()]).unwrap()["backend"],"cpu");
 }
 let mut a=original.clone();a["pipeline"]["constants"][0]["count"]=json!(1);a["pipeline"]["constants"][0]["bytes"]=json!(4);a["pipeline"]["constants"][1]["count"]=json!(3);a["pipeline"]["constants"][1]["bytes"]=json!(12);
 let mut b=a.clone();b["pipeline"]["constants"].as_array_mut().unwrap().swap(0,1);
 assert_eq!(context(&a)["features"],context(&b)["features"]);assert_ne!(context(&a)["scope"],context(&b)["scope"]);
 let mut a=original.clone();a["pipeline"]["inputs"].as_array_mut().unwrap().push(json!([[120],1]));a["pipeline"]["feedback"]=json!([[[114,111,119,115],1],[[120],0]]);a["pipeline"]["iterations"]=json!(2);
 let mut reordered=a.clone();reordered["pipeline"]["inputs"].as_array_mut().unwrap().reverse();reordered["pipeline"]["feedback"].as_array_mut().unwrap().reverse();assert_eq!(context(&a),context(&reordered));
 let mut other=a.clone();other["pipeline"]["feedback"][0][1]=json!(0);assert_ne!(context(&a)["scope"],context(&other)["scope"]);
}
#[test]
fn bounded_profile_keys_cover_large_topologies_and_unknowns_have_no_scope(){
 let mut v=base();let step=v["pipeline"]["steps"][0].clone();let mut steps=vec![];
 for i in 0..64 {let mut s=step.clone();s["id"]=json!(vec![65+i;1024]);if i>0{s["args"]=json!([{"kind":"step","index":i-1}]);}steps.push(s);}
 v["pipeline"]["steps"]=json!(steps);v["pipeline"]["outputs"]=json!([63]);let result=context(&v);assert!(result["scope"].as_str().unwrap().len()<128);assert!(serde_json::to_vec(&v).unwrap().len()>4096);
 for value in [Value::Null,json!(""),json!("A".repeat(64))] {let mut v=base();v["implementation"]["gpu_implementation_sha256"]=value;assert!(context(&v)["scope"].is_null());}
 for field in ["core_sha256","cpu_rust_sha256","javascript_sha256","runtime_host_sha256"] {let mut v=base();v["implementation"][field]=Value::Null;assert!(context(&v)["scope"].is_null());}
 let mut unknown=base();unknown["pipeline"]["steps"][0]["capacity"]=Value::Null;assert!(context(&unknown)["scope"].is_string());unknown["pipeline"]["outputs"]=json!([0]);assert!(context(&unknown).get("features").unwrap().get("output_capacity_elements").is_none());
 for (path,value) in [("/pipeline/steps/0/args/0",json!({"kind":"step","index":1})),("/pipeline/inputs/0/1",json!(99)),("/pipeline/outputs/0",json!(99)),("/pipeline/feedback",json!([[[120],0]])),("/pipeline/iterations",json!(0))] {let mut v=base();*v.pointer_mut(path).unwrap()=value;assert!(ink_abi::pipeline_context::context(&v).is_err());}
}
#[test]
fn native_and_actual_browser_wasm_compute_identical_compact_contexts(){
 let root=std::env::temp_dir().join(format!("ink-pipeline-context-{}",std::process::id()));std::fs::create_dir_all(&root).unwrap();
 let mut inputs=vec![base()];inputs.extend(mutations());let mut unpaired=base();unpaired["pipeline"]["steps"][0]["id"]=json!([0xd800]);inputs.push(unpaired);
 let cases=inputs.into_iter().map(|input|{let request=json!({"operation":"pipeline-context","request":input});let expected=ink_abi::selection::request(&request).unwrap();json!({"request":request,"expected":expected})}).collect::<Vec<_>>();
 for(name,data)in[("ink-selection.wasm",ink_abi::SELECTION_WASM),("selection.mjs",ink_abi::SELECTION_JS_SOURCE.as_bytes())]{std::fs::write(root.join(name),data).unwrap();}
 std::fs::write(root.join("cases.json"),serde_json::to_vec(&cases).unwrap()).unwrap();
 std::fs::write(root.join("run.mjs"),"import assert from 'node:assert/strict';import {readFile} from 'node:fs/promises';import {selectionRequest} from './selection.mjs';for(const c of JSON.parse(await readFile(new URL('./cases.json',import.meta.url)))){const pending=selectionRequest(c.request);c.request.request.pipeline.iterations=99;assert.deepEqual(await pending,c.expected);}").unwrap();
 let run=std::process::Command::new("node").arg(root.join("run.mjs")).output().unwrap();assert!(run.status.success(),"{}",String::from_utf8_lossy(&run.stderr));std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn proportional_sizes_and_horizons_use_bounded_measured_families_not_exact_size_keys(){
 let a=base();let before=context(&a);let mut b=a.clone();
 for port in b["pipeline"]["constants"].as_array_mut().unwrap(){port["count"]=json!(4);port["bytes"]=json!(16);}
 for step in b["pipeline"]["steps"].as_array_mut().unwrap(){step["capacity"]=json!(4);}
 b["pipeline"]["iterations"]=json!(3);let after=context(&b);assert_eq!(before["scope"],after["scope"]);assert_ne!(before["features"],after["features"]);
 let mut domains=serde_json::Map::new();for (name,value) in before["features"].as_object().unwrap(){let a=value.as_u64().unwrap();let b=after["features"][name].as_u64().unwrap();domains.insert(name.clone(),json!([a.min(b),a.max(b)]));}
 let profile=json!({"schema":1,"target_key":"device","models":{before["scope"].as_str().unwrap():{"boundary":"captured-owned","domains":domains,"backends":{"cpu":{"intercept_ns":100,"terms":{}},"gpu":{"intercept_ns":1,"terms":{}}}}}});
 let options=json!({"target_key":"device","cost_profile":profile});assert_eq!(ink_abi::selection::decide(&options,&after,&["cpu".into(),"gpu".into()]).unwrap()["backend"],"gpu");
 let mut unbounded=options.clone();unbounded["cost_profile"]["models"][before["scope"].as_str().unwrap()]["domains"].as_object_mut().unwrap().remove("iterations");assert_eq!(ink_abi::selection::decide(&unbounded,&after,&["cpu".into(),"gpu".into()]).unwrap()["backend"],"cpu");
 let mut outside=b.clone();outside["pipeline"]["iterations"]=json!(4);assert_eq!(context(&outside)["scope"],before["scope"]);assert_eq!(ink_abi::selection::decide(&options,&context(&outside),&["cpu".into(),"gpu".into()]).unwrap()["backend"],"cpu");
 // A hidden intermediate scale cannot collapse if none of the aggregates
 // exposes it. Scalar inputs and scalar outputs keep their constant sizes.
 let mut hidden=base();hidden["pipeline"]["constants"]=json!([{"type":{"kind":"u32"},"count":1,"bytes":4}]);hidden["pipeline"]["steps"][1]["result_list"]=json!(false);hidden["pipeline"]["steps"][1]["capacity"]=json!(1);
 let mut changed=hidden.clone();changed["pipeline"]["steps"][0]["capacity"]=json!(4);assert_eq!(context(&hidden)["features"],context(&changed)["features"]);assert_ne!(context(&hidden)["scope"],context(&changed)["scope"]);
}

#[test]
fn well_formed_text_and_utf16_units_have_one_canonical_identity(){
 let a=base();let mut b=a.clone();b["pipeline"]["steps"][0]["id"]=json!("a");b["pipeline"]["steps"][1]["id"]=json!("b");b["pipeline"]["inputs"][0][0]=json!("rows");b["pipeline"]["steps"][0]["args"][0]["name"]=json!("rows");assert_eq!(context(&a),context(&b));
 let mut utf16=a.clone();utf16["pipeline"]["steps"][0]["id"]=json!([0xd83d,0xde00]);let mut text=utf16.clone();text["pipeline"]["steps"][0]["id"]=json!("😀");assert_eq!(context(&utf16),context(&text));
}
