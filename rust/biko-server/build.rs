//! Embeds the web build (`web/dist`) into the binary: a table of
//! `include_bytes!`, generated into OUT_DIR, and the build's hash
//! (spec/reproducible-builds.md). Without a web build, a placeholder page is
//! embedded instead, so `cargo build` works on its own. Without the `web`
//! feature (the server inside the Mac app), nothing is: the table is empty.

use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            walk(&p, base, out);
        } else {
            let rel = p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
            out.push((rel, p));
        }
    }
}

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    if std::env::var_os("CARGO_FEATURE_WEB").is_none() {
        std::fs::write(
            out_dir.join("assets.rs"),
            "pub static WEB_BUILD: &str = \"\";\npub static ASSETS: &[(&str, &[u8])] = &[];\n",
        )
        .unwrap();
        return;
    }
    let dist = manifest
        .join("../../web/dist")
        .canonicalize()
        .ok()
        .filter(|d| d.join("index.html").exists());
    let dir = match dist {
        Some(d) => d,
        None => {
            let p = out_dir.join("web-placeholder");
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(
                p.join("index.html"),
                "<!doctype html><title>bikō</title><p>The web app isn't built. Run <code>bun run build</code> in <code>web/</code>, then rebuild the server.</p>",
            )
            .unwrap();
            p
        }
    };
    let mut files = Vec::new();
    walk(&dir, &dir, &mut files);
    // The hash: SHA-256 of `<sha256>  <path>` lines sorted by path, the same
    // as web/scripts/build-hash.mjs. Empty for the placeholder.
    let hash = if dir.join("assets").exists() {
        let mut sorted: Vec<&(String, PathBuf)> = files.iter().collect();
        sorted.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
        let mut manifest = String::new();
        for (rel, path) in sorted {
            let digest = Sha256::digest(std::fs::read(path).unwrap());
            writeln!(manifest, "{}  {rel}", hex(&digest)).unwrap();
        }
        hex(&Sha256::digest(manifest.as_bytes()))
    } else {
        String::new()
    };
    let mut src = format!(
        "/// SHA-256 of the web build's manifest; empty without a web build.\npub static WEB_BUILD: &str = {hash:?};\n\n"
    );
    src.push_str(
        "/// Every file of the web build: (path, bytes).\npub static ASSETS: &[(&str, &[u8])] = &[\n",
    );
    for (rel, path) in &files {
        writeln!(src, "    ({rel:?}, include_bytes!({:?})),", path.display().to_string()).unwrap();
    }
    src.push_str("];\n");
    std::fs::write(out_dir.join("assets.rs"), src).unwrap();
    println!("cargo:rerun-if-changed=../../web/dist");
    for (_, path) in &files {
        println!("cargo:rerun-if-changed={}", path.display());
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
