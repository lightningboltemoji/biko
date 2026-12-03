// Builds biko-wasm and generates its JS bindings into src/wasm/pkg.
// `--release` uses the size-optimized profile and runs wasm-opt.
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../..");
const workspace = join(root, "rust");
const out = resolve(here, "../src/wasm/pkg");
const release = process.argv.includes("--release");
const profile = release ? "wasm" : "dev";
const dir = release ? "wasm" : "debug";

// Paths into this checkout and Cargo's registry would otherwise end up in the
// wasm (in panic locations), making the build differ from machine to machine
// and carrying the builder's home folder. RUSTFLAGS replaces the flags in
// rust/.cargo/config.toml, so the getrandom backend is repeated here.
const cargoHome = process.env.CARGO_HOME ?? join(homedir(), ".cargo");
const rustflags = [
  "--cfg",
  'getrandom_backend="wasm_js"',
  `--remap-path-prefix=${cargoHome}=/cargo`,
  `--remap-path-prefix=${root}=/biko`,
];
// The host Cargo runs on would also end up in the wasm, through the symbol
// hashes; rustc-host.sh has every machine report the same one.
const env = {
  ...process.env,
  CARGO_ENCODED_RUSTFLAGS: rustflags.join("\x1f"),
  RUSTC_WRAPPER: join(here, "rustc-host.sh"),
};
const run = (cmd, args) => execFileSync(cmd, args, { stdio: "inherit", cwd: workspace, env });
const which = (name) => {
  const local = join(homedir(), ".cargo", "bin", name);
  return existsSync(local) ? local : name;
};

run("cargo", [
  "build",
  "-p",
  "biko-wasm",
  "--target",
  "wasm32-unknown-unknown",
  "--profile",
  profile,
]);
mkdirSync(out, { recursive: true });
const wasm = join(workspace, "target", "wasm32-unknown-unknown", dir, "biko_wasm.wasm");
run(which("wasm-bindgen"), ["--target", "web", "--out-dir", out, "--out-name", "biko_wasm", wasm]);

if (release) {
  const bg = join(out, "biko_wasm_bg.wasm");
  const before = statSync(bg).size;
  const wasmOpt = resolve(here, "../node_modules/binaryen/bin/wasm-opt");
  run(wasmOpt, [
    "-Os",
    "--strip-debug",
    "--strip-producers",
    "--enable-bulk-memory",
    "--enable-nontrapping-float-to-int",
    "--enable-sign-ext",
    "--enable-mutable-globals",
    "--enable-reference-types",
    "--enable-multivalue",
    bg,
    "-o",
    bg,
  ]);
  const after = statSync(bg).size;
  console.log(`wasm-opt: ${(before / 1e6).toFixed(2)} MB -> ${(after / 1e6).toFixed(2)} MB`);
}
