import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {ValueCodec,createValueCodec} from './value-wire.mjs';
const json=async file=>JSON.parse(await readFile(new URL(file,import.meta.url),'utf8'));
const codec=new ValueCodec(await json('schema.json')),value=await json('value.json');
const input={...value,small:BigInt(value.small),signed:BigInt(value.signed),wide:BigInt(value.wide),
 integer:BigInt(value.integer.Int),values:value.values.map(v=>({F32Bits:BigInt(v.F32Bits)})),result:{Ok:BigInt(value.result.Ok)}};
assert.throws(()=>codec.capture(input));
const captured=codec.captureExactJSON(input);
assert.deepEqual(Buffer.from(codec.encode(captured)),await readFile(new URL('expected.bin',import.meta.url)));
input.values[0].F32Bits=0n;input.result.Ok=0n;input.small=0n;
assert.equal(captured.small,0xffffffff);assert.ok(Object.is(captured.values[0],-0));assert.equal(captured.result.Ok,0xffffffff);
assert.equal(captured.wide,18446744073709551615n);assert.deepEqual(captured.integer,{Int:'123456789012345678901234567890'});
for(const options of [{nodes:0},{depth:0},{bytes:40}])assert.throws(()=>codec.captureExactJSON(input,options));
for(const [kind,valid,invalid]of [
 ['u32',[0n,4294967295n],[-1n,4294967296n]],
 ['i32',[-2147483648n,2147483647n],[-2147483649n,2147483648n]],
 ['f32',[1n,{F32Bits:0x7fa12345n}],[1n<<130n,{F32Bits:-1n},{F32Bits:4294967296n},{F32Bits:0n,extra:0}]],
 ['f64',[1n,{F64Bits:'18444492273895866369'}],[1n<<2048n]],
]){
 const scalar=await createValueCodec({kind});
 for(const v of valid)scalar.validateValue(scalar.captureExactJSON(v));
 for(const v of invalid)assert.throws(()=>scalar.captureExactJSON(v));
 if(kind==='u32'||kind==='i32')for(const v of valid)assert.throws(()=>scalar.capture(v));
}
const f32=await createValueCodec({kind:'f32'}),f64=await createValueCodec({kind:'f64'});
assert.ok(Object.is(f32.captureExactJSON(-0),-0));
assert.equal(f32.captureExactJSON(1n),1);
assert.equal(f64.captureExactJSON(1n),1);
const recursive=await createValueCodec({kind:'ref',name:'Node'},{Node:{kind:'record',name:'Node',fields:[{name:'word',type:{kind:'u32'}},{name:'next',type:{kind:'option',element:{kind:'ref',name:'Node'}}}]}});
assert.deepEqual(recursive.captureExactJSON({word:1n,next:{Some:{word:2n,next:{None:null}}}}),{word:1,next:{Some:{word:2,next:{None:null}}}});
assert.throws(()=>recursive.captureExactJSON({word:1n,next:{None:null},extra:0}));
console.log('exact JSON capture matched independent Rust wire bytes, raw floats, wide integers, ownership and resource controls');
