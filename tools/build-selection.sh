#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
node <<'BUILD'
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const {execFileSync} = require('node:child_process');
const assert = require('node:assert/strict');
const env = {...process.env};
const target = path.resolve(env.CARGO_TARGET_DIR || 'target');
const home = path.resolve(env.CARGO_HOME || path.join(os.homedir(), '.cargo'));
const roots = new Map();
for (const [dir, label] of [[process.cwd(), '/ink-abi'], [home, '/cargo'], [target, '/target']]) {
  for (const root of [dir, ...(fs.existsSync(dir) ? [fs.realpathSync(dir)] : [])]) {
    if (root !== path.parse(root).root) roots.set(root, label);
  }
}
const flags = [...roots].sort(([a],[b]) => a.length - b.length).map(([from, to]) => {
  assert(!from.includes('\x1f'), 'invalid rustflags separator in build path');
  return '--remap-path-prefix=' + from + '=' + to;
});
// Build the checked-in asset independently of caller-specific target flags.
env.CARGO_ENCODED_RUSTFLAGS = flags.join('\x1f');
delete env.RUSTFLAGS;
execFileSync('cargo', ['build', '--locked', '--release', '--lib', '--target-dir', target,
                       '--target', 'wasm32-unknown-unknown'], {env, stdio: 'inherit'});
const bytes = fs.readFileSync(path.join(target, 'wasm32-unknown-unknown/release/ink_abi.wasm'));
const mod = new WebAssembly.Module(bytes);
assert.deepEqual(WebAssembly.Module.imports(mod), []);
// Some Rust linker releases also publish these two boundary addresses.
const api = WebAssembly.Module.exports(mod).filter(x =>
  x.kind !== 'global' || !['__data_end','__heap_base'].includes(x.name));
assert.deepEqual(api.map(x => [x.name,x.kind]).sort(), [
  ['ink_selection','function'], ['ink_selection_alloc','function'],
  ['ink_selection_free','function'], ['memory','memory']
]);
for (const [dir, label] of roots) {
  if (dir !== label) assert(!bytes.includes(dir + path.sep), 'found a local build path');
}
fs.writeFileSync('selection.wasm', bytes);
BUILD
set -- src/pipeline_context.rs src/selection.rs src/joint_domain.rs src/adaptive.rs src/objective.rs src/usage.rs src/lib.rs Cargo.lock Cargo.toml src/selection.mjs
if command -v sha256sum >/dev/null 2>&1; then
  sha256sum "$@" > selection.sources.sha256
else
  shasum -a 256 "$@" > selection.sources.sha256
fi
