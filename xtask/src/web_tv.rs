//! `cargo xtask web-tv [--dev]`: build the WebAssembly bundle for TVs.
//!
//! Why this doesn't just call `dx build`:
//! 1. **WASM features.** Since Rust 1.87 the default `wasm32-unknown-unknown`
//!    output uses reference-types, multivalue, bulk-memory and more. 2020 TVs
//!    (webOS 5 = Chromium 68, Tizen 5.5 = Chromium 69) only run the original
//!    WebAssembly "MVP", and even 2023 TVs (Chromium 94) lack reference-types.
//!    Rust's documented fix is a pinned nightly with `-Ctarget-cpu=mvp` and
//!    `-Zbuild-std` (the precompiled std uses the newer features):
//!    <https://doc.rust-lang.org/rustc/platform-support/wasm32-unknown-unknown.html>
//! 2. **dx's optimizer.** `dx` always runs `wasm-opt` with
//!    `--enable-reference-types --enable-bulk-memory ...`, which reintroduces
//!    those features. We run `wasm-opt --mvp-features` ourselves instead.
//! 3. **file:// loading.** Packaged TV apps can't use ES modules from file://,
//!    so the glue is bundled into one classic script (see `crates/lumara-app/tv/boot.js`).
//!
//! Every build is checked with `wasm-tools validate --features mvp`, so a
//! regression fails here instead of on a viewer's TV.
//!
//! Output: `target/lumara-tv/dist/` with `index.html`, `lumara.js`, `lumara_bg.wasm`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Pinned nightly used only for TV builds. Bump deliberately (and re-run the
/// compat matrix). Override with `LUMARA_TV_TOOLCHAIN`.
pub const TV_TOOLCHAIN: &str = "nightly-2026-10-10";

/// Runs the whole pipeline.
pub fn run(root: &Path, dev: bool) -> Result<(), String> {
    let toolchain =
        std::env::var("LUMARA_TV_TOOLCHAIN").unwrap_or_else(|_| TV_TOOLCHAIN.to_string());
    let out = root.join("target").join("lumara-tv");
    let stage = out.join("stage");
    let dist = out.join("dist");
    for d in [&stage, &dist] {
        if d.exists() {
            fs::remove_dir_all(d).map_err(|e| format!("cannot clean {}: {e}", d.display()))?;
        }
        fs::create_dir_all(d).map_err(|e| format!("cannot create {}: {e}", d.display()))?;
    }

    // 1. Compile to MVP-only WebAssembly with a rebuilt std.
    println!("→ compiling (toolchain {toolchain}, target-cpu=mvp, build-std)");
    let mut cargo = Command::new("cargo");
    cargo
        .current_dir(root)
        .env("RUSTUP_TOOLCHAIN", &toolchain)
        .env(
            "RUSTFLAGS",
            "-Ctarget-cpu=mvp --cfg getrandom_backend=\"wasm_js\"",
        )
        .args([
            "build",
            "--package",
            "lumara-app",
            "--target",
            "wasm32-unknown-unknown",
            "--profile",
            "wasm-release",
            "-Zbuild-std=std,panic_abort",
        ]);
    if dev {
        cargo.args(["--features", "devtools"]);
    }
    run_cmd(cargo, "cargo build")?;
    let raw = root.join("target/wasm32-unknown-unknown/wasm-release/lumara-app.wasm");

    // 2. Generate the JS glue. wasm-bindgen-cli must match the library version exactly.
    let wb_version = locked_version(root, "wasm-bindgen")?;
    let wasm_bindgen = find_tool(&format!("wasm-bindgen-{wb_version}"), "wasm-bindgen")
        .ok_or(format!("wasm-bindgen {wb_version} not found. Install with: cargo install --locked wasm-bindgen-cli --version {wb_version}"))?;
    println!("→ wasm-bindgen {wb_version}");
    let mut wb = Command::new(&wasm_bindgen);
    wb.args([
        "--target",
        "web",
        "--no-typescript",
        "--out-name",
        "lumara",
        "--out-dir",
    ])
    .arg(&stage)
    .arg(&raw);
    run_cmd(wb, "wasm-bindgen")?;

    // 3. Optimize for size without enabling any post-MVP feature.
    let wasm_opt = find_tool("binaryen-", "wasm-opt")
        .ok_or("wasm-opt not found. Install binaryen (or run any `dx build --release` once, which downloads it).")?;
    println!("→ wasm-opt -Oz --mvp-features");
    let mut opt = Command::new(&wasm_opt);
    opt.arg(stage.join("lumara_bg.wasm"))
        .args([
            "--mvp-features",
            "-Oz",
            "--strip-debug",
            "--strip-producers",
            "-o",
        ])
        .arg(dist.join("lumara_bg.wasm"));
    run_cmd(opt, "wasm-opt")?;

    // 4. Prove the result runs on a 2020 TV engine.
    println!("→ wasm-tools validate --features mvp");
    let mut validate = Command::new("wasm-tools");
    validate
        .args(["validate", "--features", "mvp"])
        .arg(dist.join("lumara_bg.wasm"));
    run_cmd(
        validate,
        "wasm-tools validate (install with `cargo install --locked wasm-tools`)",
    )?;

    // 5. Bundle polyfills + boot loader + glue into one classic script for Chromium 68.
    let tv_src = root.join("crates/lumara-app/tv");
    for f in ["boot.js", "polyfills.js"] {
        fs::copy(tv_src.join(f), stage.join(f)).map_err(|e| format!("cannot stage {f}: {e}"))?;
    }
    let esbuild = find_tool("esbuild-", "esbuild")
        .ok_or("esbuild not found. Install it (npm i -g esbuild) or run any `dx build` once, which downloads it.")?;
    println!("→ esbuild (iife, chrome68)");
    let mut es = Command::new(&esbuild);
    es.arg(stage.join("boot.js"))
        .args([
            "--bundle",
            "--format=iife",
            "--target=chrome68",
            "--minify",
            "--log-level=error",
        ])
        .arg(format!("--outfile={}", dist.join("lumara.js").display()));
    run_cmd(es, "esbuild")?;
    fs::copy(tv_src.join("index.html"), dist.join("index.html"))
        .map_err(|e| format!("cannot copy index.html: {e}"))?;

    let size = |f: &str| {
        fs::metadata(dist.join(f))
            .map(|m| m.len() / 1024)
            .unwrap_or(0)
    };
    println!(
        "✔ TV bundle ready in {} (lumara_bg.wasm {} KB, lumara.js {} KB){}",
        dist.display(),
        size("lumara_bg.wasm"),
        size("lumara.js"),
        if dev {
            " [DEV BUILD: includes devtools, never publish]"
        } else {
            ""
        }
    );
    Ok(())
}

/// Runs a command, turning a non-zero exit into an error naming the step.
fn run_cmd(mut cmd: Command, step: &str) -> Result<(), String> {
    let status = cmd
        .status()
        .map_err(|e| format!("{step}: could not start ({e})"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{step} failed ({status})"))
    }
}

/// Reads a package's exact version from Cargo.lock.
fn locked_version(root: &Path, package: &str) -> Result<String, String> {
    let lock = fs::read_to_string(root.join("Cargo.lock"))
        .map_err(|e| format!("cannot read Cargo.lock: {e}"))?;
    let needle = format!("name = \"{package}\"\nversion = \"");
    let start = lock
        .find(&needle)
        .ok_or(format!("{package} is not in Cargo.lock"))?
        + needle.len();
    let end = lock[start..].find('"').ok_or("malformed Cargo.lock")? + start;
    Ok(lock[start..end].to_string())
}

/// Finds a tool: first the Dioxus CLI's pinned download cache (`~/.dx/tools/<dir_prefix>*`),
/// then `PATH`. `binary` is the executable name without extension.
fn find_tool(dir_prefix: &str, binary: &str) -> Option<PathBuf> {
    let exe = if cfg!(windows) {
        format!("{binary}.exe")
    } else {
        binary.to_string()
    };
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from);
    if let Some(tools) = home.map(|h| h.join(".dx").join("tools"))
        && let Ok(entries) = fs::read_dir(&tools)
    {
        let mut dirs: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with(dir_prefix))
            })
            .collect();
        dirs.sort();
        for d in dirs.iter().rev() {
            for candidate in [d.join(&exe), d.join("bin").join(&exe)] {
                if candidate.exists() {
                    return Some(candidate);
                }
            }
        }
    }
    let ok = Command::new(binary)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    ok.then(|| PathBuf::from(binary))
}
