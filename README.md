# Ink ABI

One transport contract for Ink's Rust, JavaScript, Wasm and GPU backends.

`ink-abi` owns value descriptors and packed numeric layouts,
and host execution decisions. It has no compiler or knowledge-store dependency.
Every backend pins this repository. Generated hosts consume its exported sources.

* Records use declaration-order fields; vectors use element order. Packed values
  use little-endian 32-bit words, with low/high words for `u64` and exact IEEE bits
  for `f32`; binary64 `f64` uses two words retaining all 64 IEEE bits. Lists carry a separate element count. Nested variable-length values
  use tagged value transport rather than the flat compute layout.
* `describe` derives one descriptor from the checked type environment.
  `flat_width` checks target eligibility. Native and JavaScript packing implement
  these descriptors and share conformance fixtures, including malformed inputs.
* The `f64` descriptor accepts finite numeric carriers or exact
  `{"F64Bits":"unsigned decimal u64"}` tags. Checked tags reject numeric bit
  payloads, noncanonical decimal strings and extra fields. Wire transport always
  materializes exact bit tags; ordinary packed materialization may return finite
  numbers. Typed JSON emits finite numeric values only and preserves negative
  zero. The handle kind appends F64 at tag 9; older kinds retain their numbers.
  This transport capability grants no GPU binary64 arithmetic or proof authority.
* `selection::decide` is the only adaptive/static decision implementation. Browser
  hosts execute the same Rust through the included Wasm module. The common
  `features` function computes workload counts from transport/stage descriptors.
* The shared packed JavaScript source also exports `capture(value, descriptor)`.
  It eagerly owns the packed input domain as native JavaScript values, with
  exact rounding, raw nonfinite tags, element count, byte size and finite flags.
  Ordinary floats need no word packing. CPU/GPU transport can be materialized
  later with `pack(capture.javascript, descriptor)`; owned U32 lists already
  supply that transport. This does not select a backend or cache a computation.
  With deeply frozen flat F32 metadata, ordinary same-realm Float32Array inputs
  of at least 64 elements can snapshot their finite words directly. Packing still
  rejects numeric NaN/infinity and retains signed zero/subnormals.
  `captureTransport` preserves capture semantics while preferring words: eligible inputs of at least 128
  elements provide owned transport words and lazily materialize the ordinary
  JavaScript Array only when requested; small captures retain eager Arrays.
  Source mutation after capture cannot change either representation. Modified
  iterators, subclasses, shadowed lengths, mutable metadata and tagged inputs
  retain the ordinary checked traversal. Every changed input is checked afresh.
  Ordinary `capture` keeps its existing eager native representation. Runtime uses
  transport preference only for a known CPU/GPU preparation; JavaScript or unknown
  backend choices retain native capture.
* `numericDestination(descriptor, typedArray, count)` validates caller-owned
  flat numeric List destinations and exposes their word view to host adapters.
  `unpack` copies directly into matching F32/F64/U32/I32/U64 typed destinations,
  retaining signed zero, infinities and exact NaN payloads. Ordinary Array
  destinations retain their public numeric/tag carriers. Intrinsic typed-array
  bounds ignore shadowed host properties; capacity errors precede writes and
  destination tails stay untouched. This changes transport, not arithmetic.

## Descriptor construction

`Schema::check_shape` runs the same checks as `Schema::new` on borrowed
descriptors when a caller only needs to know whether a binary codec is
available. Construct a full schema to validate a value or obtain its identity.
The signature builder collects reached names during validation and reuses
an encoding buffer. The canonical descriptor, field order and hash stay the same.

`descriptor_size::estimate` computes lower bounds on compact descriptor
length in both UTF-8 bytes and UTF-16 code units. It counts each occurrence
of a shared record without constructing copies of its subtree. Unknown
shapes and cycles do not contribute a bound. For acyclic records it can also
identify expansions that necessarily exceed the existing schema node limit.
An estimate cannot establish validity, remove an exported type, or authorize
a conversion. Backends apply their own file and engine limits.

Saved prices are untrusted profitability evidence. They bind an exact target key,
compiled scope, execution boundary and observed feature domain. Missing evidence,
out-of-domain inputs or missing CPU estimates retain the compiled CPU baseline.
An alternative needs more than 10% predicted savings. Hosts perform no probe runs.
Runtime owns device failure, resource limits and CPU fallback; it supplies the
eligible candidates. This package grants no mathematical admission authority.

`pipeline_context::context` (browser request `operation:"pipeline-context"`)
returns the shared `scope`, `boundary`, `features` and `required_domains` for a
complete captured packed pipeline. The compact `ink-complete-pipeline-v1` hash
binds code identities, port types and proportional list shapes, stage wiring and
dispatch counts, selected outputs, simultaneous feedback and ordinary/prepared
lifetime. The common size scale and iteration horizon remain bounded model
features. Names normalize to UTF-16 code units on both hosts. Scalar shapes and
unobservable intermediate sizes stay exact. Missing implementation identities
produce no usable scope; unknown output capacity is omitted, never priced as zero.
Every required feature must have an observed model domain before selection.
Historical scalar-call and resident-lifecycle scopes retain separate contracts.
This metadata does not establish comparable cold/warm setup costs, compiler
correctness, profitability, or an optimal placement.

Schema-3 cost profiles require `support` on every backend model. It contains
the domain feature names, affine `equalities` and convex `inequalities`. A row
contains canonical integer strings `[constant, coefficient, ...]`; its expression
must equal zero or be at most zero, respectively. Each domain has at most five
features and 4096 constraints, with at most 256 decimal digits per integer.
Features are evaluated as exact binary64 dyadic values, without tolerance
widening. Predictions outside a backend's joint domain are omitted; without
a supported CPU prediction the decision retains CPU. This executes saved
constraints only, with no runtime hull construction, fitting or measurements.
Schema-1/2 profiles retain their older per-feature checks; support metadata in
those versions is rejected. Model data remains untrusted profitability evidence.

Run `cargo test --locked` with Node available. To rebuild browser decisions, install
`wasm32-unknown-unknown` and run `tools/build-selection.sh`. The committed Wasm and
source fingerprint travel together; CI checks the fingerprint, tests that artifact,
then rebuilds and repeats conformance. A compiler upgrade may change Wasm bytes.

The rebuild uses the configured Cargo target directory and replaces local
checkout, dependency and target prefixes with stable labels. It sets the
compiler flags for this artifact independently of caller rustflags. Before
replacing the file it checks the import list, exported API and build paths.
Rust linkers may also expose the `__data_end` and `__heap_base` globals.
Two independent macOS ARM64 builds with Rust 1.90.0, including different
dependency caches, produced the same 715,263 bytes. Use the checked-in
module for distribution and verify its digest when pinning a release.

## License

Project code and documentation are [MIT licensed](LICENSE). Third-party dependencies,
vendored projects and research data retain their own licenses and notices.

## JSON and portable values

`value_wire::Schema` defines schema-bound `ink-value-wire-v1` buffers. It encodes,
decodes and validates ordinary declared values with byte/node/depth budgets.
Validated Rust views support borrowed field, sum, text and sequence access;
forward sequence iteration is linear. `source_contract` in `wire_contract`
derives the same signatures for every lowering from serialized checked types.
A lowering that already has the full declared parameters, results and named
record descriptions can use `described_contract`. Both paths validate the
same argument and result schemas. Never pass narrowed input projections or
a private storage layout. Temporary owners are unsupported public wire values.

`json_value` preserves exact numeric tokens and rejects duplicate keys, malformed
Unicode and invalid JSON. `JsonCodec` binds the ordinary JSON knowledge-library
shape; `TypedJsonCodec` in `typed_json` supplies fallible conversions for arbitrary
supported descriptors. Public JSON uses exact decimal conversion for Int/words;
non-finite f32 is binary-only. JavaScript sources expose equivalent codecs, a
bounded byte visitor and `JsonCodec.validateBinary` without a document tree.
JavaScript `ValueCodec.validateValue(value, limits)` checks logical values and
their encoded byte/node/depth budgets without allocating an encoded buffer.
`ValueCodec.capture(value, limits)` additionally constructs an owned canonical
logical tree in that same traversal, equivalent to `decode(encode(value))` for
stable inputs. It never retains caller containers. `ValueCodec.copy(value, limits)`
copies stable, already well-typed values under the caller-trusted contract; it
retains resource accounting but does not validate shapes/ranges. External values
must use `capture` or a checked wire boundary. Aliases in the input may become
separate owned nodes, as in a wire round trip. These are operational mechanisms,
not mathematical rewrite certificates.
Immutable schema edges are resolved once, and single-child validation uses an
iterative traversal. `encode` writes framed values forward into one growing buffer. JSON text
conversion uses logical validation or direct binary emission as appropriate;
neither path constructs and discards a second encoded document.
`JsonCodec` fuses the same encoded byte/node/depth accounting into text parsing
and rendering after checking the complete recursive JSON schema.
Logical JSON rendering accumulates a bounded string directly. It preserves exact
numeric tokens, member order, duplicate rejection and Unicode checks; consumers
may still incur string flattening, so performance evidence includes complete
UTF-8 output consumption as well as returned text.
Value codecs reuse private immutable default resource policies. Each invocation
retains independent counters; arbitrary supplied limits are still normalized and
checked. Encoders copy byte/depth limits into their per-invocation scalar state,
including when an encoder is reused after failure or entered recursively.
Decoder binding traverses the complete recursive descriptor graph to reserve
auxiliary resources. Compact decoding needs a `DataView` only for fixed numeric
lanes; records wider than four fields need a reusable property descriptor.
These flags stay in private codec state and do not mutate the shared plan shape.
All byte, node, depth, tag and Unicode checks remain active.
Single-field record decoders bind the child's reader directly while retaining
both node/depth charges and, for portable values, both frame-end checks in their
original order. Read operations and checked node entrypoints remain separate
internal mechanisms; this does not grant source rewrite authority.
`ValueCodec.visitSpans(bytes, visitor, limits, names)` supplies validated node body
offsets without allocating a byte view per callback. The optional nominal-name
filter suppresses callbacks only; all nodes still undergo structural validation.
Untrusted descriptors use async `createValueCodec`; the synchronous constructor
consumes trusted compiler metadata. Keep transport, codec checking and mathematical
rewrite authority separate. See the distribution's `docs/json-and-portable-values.md`
and run `cargo test --locked`, including cross-language adversarial fixtures.

`ValueCodec.captureExactJSON(value, limits)` is an explicit boundary for JSON
readers that preserve integer tokens as BigInt. It applies the descriptor's
existing scalar meaning, retains wide integers and exceptional float bits,
returns finite floats through public numeric carriers, and detaches composite
inputs. Ordinary `capture` keeps its strict public input API. Both paths retain
the existing node, depth and byte limits. See the independent Rust wire comparison
and rejection controls in `tests/fixtures/exact-json-capture.mjs`.


`createCompiledValueCodec(descriptor, read)` is for trusted emitted materialisers.
Its portable and compact decoders run the complete generic validator before
invoking the literal typed reader synchronously. The reader constructs owned
values with static field names; it is not a validation certificate or a safe API
for arbitrary callbacks. Untrusted schemas continue to use `createValueCodec`.
Buffer/header/schema, Unicode, count and resource checks remain independent of
the generated materialiser, and generic decoding remains a conformance oracle.

Trusted emitters may instead use `createFusedValueCodec(descriptor, read)`.
Its reader checks headers, each nested frame, source node/depth limits, scalar
widths, Boolean/sum tags, UTF-8, canonical Int/Id/enum text, vector lengths and
canonical compact counts while constructing owned values. Emitters must bracket
every source node with `frame()/finish()`, use typed text reads and counted
sequence reads, and preserve the exact descriptor. This contract is a backend
correctness obligation; an arbitrary callback does not prove correspondence to
the schema. The independent generic decoder remains the adversarial oracle.
Structural admission does not establish JSON number grammar or unique members.

### Plain JavaScript object boundary

`JsonCodec.fromJS(value, limits)` captures a plain JavaScript object tree as the
existing library `Json` datatype without serializing or parsing JSON text.
`JsonCodec.toJS(value, options)` returns fresh plain objects and arrays. These
methods are opt-in JavaScript adapters: native Rust/Rust/Wasm codecs, source types,
wire formats, pure calls and state execution are unchanged. Existing paths do
not invoke the adapters or allocate their traversal state.

Accepted host values are null, booleans, well-formed strings, finite Numbers,
BigInts, dense plain arrays, and plain objects with `Object.prototype` or null
prototype in the current realm. Object fields must be enumerable own string-keyed
data properties. Cycles, sparse/decorated arrays, symbols, accessors, hidden
properties, undefined, functions and class instances reject rather than being
silently dropped or coerced. `toJSON` is never invoked. Repeated references are
copied independently; containers and object identity are not retained. Returned
objects have ordinary prototypes; even `__proto__` is an own data property.
Use declared value codecs for typed-array or other schema-specific inputs.
Callers keep inputs stable. Proxy reflection traps can execute; these adapters
are data validators, not a sandbox for hostile JavaScript code.

Numbers become their JavaScript decimal spelling, with negative zero preserved.
BigInts become exact integer tokens; the `Json` type does not retain a separate
BigInt tag. On return, `numbers: 'number'` is the default and rejects overflow,
underflow and decimal values that would change on Number reserialization.
`numbers: 'bigint'` converts every number to an exact integer, rejecting fractions
and integer magnitudes over 4096 decimal digits. `numbers: 'string'` returns all
numeric tokens unchanged as strings. Numeric token spelling and JSON member
order may be lost in ordinary JS objects; retain `Json` or text when those matter.

Both methods enforce existing portable-value byte/node/depth limits and Unicode
checks, and reject malformed tagged values or duplicate members on return.
The boundary is explicit:

```js
const documents = new JsonCodec(valueCodecs.identity.result);
const document = documents.fromJS({title: 'hello', nested: [true, null]});
const result = callOwned('mark_received', [document]);
if (Object.hasOwn(result, 'Ok')) console.log(documents.toJS(result.Ok));
```

### Direct construction into a compiled JavaScript value

`JsonCodec.parseCompiled(compiledCodec, text, limits)` targets the generated
codec's generic typed builder and returns its opaque handle. The schema identity
must match the JSON codec. Parsing retains the normal grammar, duplicate-key,
Unicode, exact numeric-token, member-order and resource checks. No complete
logical `Json` tree or binary buffer is required between parsing and construction.
The generated builder alone owns private nodes and the selected representation.
A handle can be passed to `callCompiled`, encoded or materialised through its
own module's compiled codecs; it is not a transferable JavaScript object.

This explicit JavaScript adapter adds no source primitive or implicit conversion
in existing calls. It makes no unconditional performance promise. Format validity
also remains distinct from source typing: constructing a String leaf does not
prove it is a valid JSON number token. Rendering retains its format checks.

`JsonCodec.stringifyCompiled(compiledCodec, handle, limits)` renders through a
generated codec's generic, literal typed reducer. It avoids materialising a
logical `Json` tree, preserves exact number tokens and member order, and checks
numeric grammar, Unicode, duplicates and output bytes. Source resource limits
still apply. A `Result<Json,E>` output requires `{unwrapResult:true}` and rejects
Err; this option does not turn a failed action into a successful one. The codec
must match the exact JSON schema. This explicit adapter leaves ordinary
`stringify` calls unchanged; lifecycle measurements determine profitability.

An optional `createJsonQuoter({maxEntries, maxBytes})` reuses escaped immutable
strings and their exact UTF-8 lengths. Pass a quoter from the same module as
`{quoter}` to `stringifyCompiled`. Source validation, duplicates, member order,
exact numeric tokens and output budgets still apply on every call, including
hits. `quote(string)` returns text; `token(string)` returns a frozen
`{text, utf8Bytes}` pair. `clear()` releases retained entries and `stats()` reports
entries, estimated payload bytes, hits and misses. Entry caps also bound separate
container overhead; the payload estimate is not a measured process-heap limit.

The cache is explicit and no default selects it. A repeated Unicode-rendering
experiment saved about 21–24% over complete 256-render sessions including cache
construction and first fill; short sessions, numeric data and cold renders were
mixed or slower. These observations are specific to the recorded workload and
shared host. Profile the full lifecycle and retained memory before choosing it.

### Agreed-schema JavaScript transport

`valueCodec.compact()` returns a cached `CompactValueCodec` with the exact same
schema identity. Both peers must agree on that identity and
`ink-value-session-v1` before exchanging bytes. The buffer cannot identify its
own schema. This is an explicit transport choice, not a change to
`ink-value-wire-v1`, native ABI values or portable state checkpoints.

A message begins with byte `1`. Records concatenate declaration-order children;
Unit has no payload. Bool and Option/Result discriminants occupy one byte. Words
and raw f32 bits retain the portable format's fixed little-endian representation.
Strings, exact Int, IDs and enums carry a canonical unsigned LEB128 byte length
and UTF-8. Lists/vectors carry a canonical unsigned LEB128 element count. Counts
are at most u32 and use at most five bytes; redundant leading groups reject.
There are no per-node frame lengths or per-message schema hashes. The same hard
byte/node/depth limits apply, counting the version byte and every logical node.

`encode`, `decode` and `validate` check all schema constraints. Decoding returns
owned values and encoding returns a fresh byte buffer. SharedArrayBuffer,
truncated scalars/text, invalid Unicode/tags/counts and trailing bytes reject.
Raw non-finite f32 bits and exact decimal Int survive. The implementation is
currently JavaScript; compiled JavaScript modules expose `callCompact` for pure
functions, with the same preconditions and results as `callBinary`.

These operational codecs are trusted implementations validated by adversarial
fixtures and source/reference comparisons. Tests are not formal codec round-trip
proofs, and a transport negotiation or measurement grants no rewrite authority.

Encoders reuse at most 4096 bytes of private scratch per codec and discard larger
workspaces. Every result is a fresh byte buffer. Reentrant getter calls use a
separate workspace; failed calls release the active workspace. The input value is
never retained. Short ASCII text decoding avoids a temporary byte view; other
text uses the same fatal UTF-8 decoder. Portable headers compare all 40 bytes in
little-endian word groups, using the decoder's existing DataView.

Portable and compact JavaScript decoding lazily bind operations to the complete descriptor
plan on the first materialisation. It uses ordinary closures and a bounded cursor,
without eval or runtime source generation. Every scalar, tag, frame, count and
resource bound remains checked. The generic scanner remains the independent
validation/visitor implementation; malformed-input fixtures compare both paths.
Encoding-only and validation-only users do not construct decoder operations.
The compact validator remains independent of the descriptor-bound decoder and
checks canonical counts even for zero-width Unit collections. Recursive records,
large records, prototype-named fields and owned bit/value carriers are covered.

JavaScript `JsonCodec.parseCompact(text, limits)` and
`TypedJsonCodec.parseCompact(text, limits)` emit agreed-schema transport directly
from JSON tokens without constructing a logical value tree. Record fields emit in
declaration order, arbitrary JSON retains member order and exact number tokens,
and the complete generic compact validator checks the finished bytes. This is
JavaScript transport support, independent of portable checkpoints.

Both forward writers expose `beginCount()` / `endCount(offset, count)`. The compact
writer reserves one prefix byte and grows it to the canonical count only after
the sequence is complete; limits apply to final byte size, with no five-byte
temporary prefix requirement. Every `frame` charges a node and depth, and
`encodeWith` additionally validates complete schema conformance. Literal generated
writers may use balanced `openFrame()` / `closeFrame(offset)` calls to avoid
allocating callbacks at each node; these charge the same limits and unfinished
frames reject. Any exception abandons that writer invocation. Callback failure
or reentry cannot reuse a partially active writer. Prefix insertion and record
permutation are trusted bounded byte operations, not algebraic rewrite authority.

`ink_abi::usage` computes bounded access summaries (locality, sizes, operation
mixes, invalidations and phase drift); browser callers use the same Rust through
`selectionRequest({operation: 'usage-summary', events, previous, overflow})`.
These sampled diagnostics contain no raw payloads and grant no proof authority.

`json_lookup::Lookup` and JavaScript `createJsonLookup` provide optional owned JSON
read views with incremental member-offset indexes. They preserve exact tokens,
order, missing/null and failed-update atomicity. Explicit `set` invalidates only
indexes at/below its object; a root replacement clears all. Entry/charged-byte
budgets and per-lookup construction work are bounded; charged bytes are not a
heap measurement. They do not replace compiled source actions.

Cost profile schema 2 preserves the schema-1 linear terms and adds optional
`products` to each backend price: `{"features":["input_elements","iterations"],
"coefficient_ns":10}`. There are at most 32 products, with two or three factors
each. Every factor is an existing workload feature with an explicit observed
domain. Coefficients remain finite, nonnegative and bounded. The native/Wasm
selector evaluates the same expression and retains its CPU comparison and 10%
minimum predicted saving. Schema 1 cannot contain these terms, so an older
consumer rejects the new schema instead of silently ignoring part of a price.
These expressions are profitability estimates, never proof premises.
