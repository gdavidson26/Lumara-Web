//! `cargo xtask web-repo --out <dir>`: brings a checkout of the public
//! **Lumara-Web** repository up to date with this repo.
//!
//! Why it exists: Lumara Web ships as built files inside the public Companion
//! plugin zips, and MPL-2.0 (§3.2) asks that anyone who gets those files can get
//! their source. This repo stays private for now, so the public Lumara-Web repo
//! carries a source snapshot of exactly the files Lumara Web is built from, and
//! its GitHub Releases hold the matching `Lumara-Web-<version>.zip`.
//!
//! What it does:
//! 1. Refuses to run when any published path has uncommitted changes, so the
//!    snapshot is always one commit of this repo (printed for the commit
//!    message over there).
//! 2. Empties `<dir>` (keeping `.git`) and extracts [`PATHS`] at `HEAD` with
//!    `git archive`, so ignored or untracked files can never leak into it.
//! 3. Moves the repo's own front page from `platforms/web/repo/` (README,
//!    SECURITY.md, `.gitignore`, CI workflow) to the root, copies the web changelog to
//!    `CHANGELOG.md`, drops the in-progress release notes, and points the
//!    links that name this private repo at the public one ([`retarget`]).
//!
//! It never commits, pushes or publishes; the steps after it are in
//! CONTRIBUTING.md ("Releasing a platform").

use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

/// Everything Lumara Web is built from (the workspace, the crates, the build
/// CLI and the mock server that the adapter tests use), plus the license and
/// legal texts. The TV/Android platform folders, the plugin and the private
/// working notes are not part of it.
const PATHS: [&str; 14] = [
    ".cargo",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "clippy.toml",
    "deny.toml",
    "LICENSE",
    "NOTICE",
    "CODE_OF_CONDUCT.md",
    "crates",
    "tools/lumara-mock",
    "xtask",
    "platforms/web",
    "legal",
];

/// Where the public repo's root files live in this repo.
const FRONT: &str = "platforms/web/repo";

/// Files under the root that only make sense here (release notes in progress).
const DROP: [&str; 1] = ["platforms/web/UNRELEASED.md"];

/// The files whose links name this repo and are rewritten to the public one.
/// (The public repo has its own SECURITY.md in [`FRONT`].)
const RETARGET: [&str; 1] = ["Cargo.toml"];

/// The public repository's GitHub name.
pub const PUBLIC_REPO: &str = "gdavidson26/Lumara-Web";

/// Entry point.
pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let out = args
        .iter()
        .position(|a| a == "--out")
        .and_then(|i| args.get(i + 1))
        .ok_or("usage: cargo xtask web-repo --out <public repo checkout>")?;
    let out = Path::new(out);
    if !out.join(".git").exists() {
        return Err(format!("{} is not a git checkout", out.display()));
    }

    let dirty = git(root, &["status", "--porcelain", "--"], &PATHS)?;
    if !dirty.trim().is_empty() {
        return Err(format!(
            "commit these first, the snapshot must match a commit:\n{dirty}"
        ));
    }
    let commit = git(root, &["rev-parse", "HEAD"], &[])?.trim().to_string();

    clear(out)?;
    extract(root, out)?;

    // The public repo's own root files.
    let front = out.join(FRONT);
    copy_tree(&front, out)?;
    fs::remove_dir_all(&front).map_err(|e| format!("{}: {e}", front.display()))?;
    for rel in DROP {
        let p = out.join(rel);
        if p.exists() {
            fs::remove_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        }
    }
    fs::copy(
        out.join("platforms/web/CHANGELOG.md"),
        out.join("CHANGELOG.md"),
    )
    .map_err(|e| format!("CHANGELOG.md: {e}"))?;
    for rel in RETARGET {
        let p = out.join(rel);
        let text = fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        fs::write(&p, retarget(&text)).map_err(|e| format!("{}: {e}", p.display()))?;
    }

    println!(
        "✔ {} now holds Lumara Web's source at {commit}",
        out.display()
    );
    println!("  Next: review `git -C <dir> status`, commit (name the commit above), push main.");
    Ok(())
}

/// Runs git in `root` and returns its output.
fn git(root: &Path, args: &[&str], paths: &[&str]) -> Result<String, String> {
    let o = Command::new("git")
        .current_dir(root)
        .args(args)
        .args(paths)
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if !o.status.success() {
        return Err(format!(
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}

/// Removes everything in the checkout except `.git`.
fn clear(out: &Path) -> Result<(), String> {
    for entry in fs::read_dir(out).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_name() == ".git" {
            continue;
        }
        let p = entry.path();
        let r = if p.is_dir() {
            fs::remove_dir_all(&p)
        } else {
            fs::remove_file(&p)
        };
        r.map_err(|e| format!("remove {}: {e}", p.display()))?;
    }
    Ok(())
}

/// `git archive HEAD <PATHS>` unpacked into `out` (committed files only).
fn extract(root: &Path, out: &Path) -> Result<(), String> {
    let archive = Command::new("git")
        .current_dir(root)
        .args(["archive", "--format=tar", "HEAD", "--"])
        .args(PATHS)
        .output()
        .map_err(|e| format!("git archive: {e}"))?;
    if !archive.status.success() {
        return Err(format!(
            "git archive: {}",
            String::from_utf8_lossy(&archive.stderr)
        ));
    }
    let mut tar = Command::new("tar")
        .args(["-x", "-f", "-", "-C"])
        .arg(out)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("tar: {e}"))?;
    tar.stdin
        .take()
        .ok_or("tar: no stdin")?
        .write_all(&archive.stdout)
        .map_err(|e| format!("tar: {e}"))?;
    let status = tar.wait().map_err(|e| format!("tar: {e}"))?;
    if !status.success() {
        return Err("tar failed to unpack the snapshot".into());
    }
    Ok(())
}

/// Copies a folder's contents into another, keeping the layout.
fn copy_tree(src: &Path, dst: &Path) -> Result<(), String> {
    for entry in fs::read_dir(src).map_err(|e| format!("{}: {e}", src.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let target = dst.join(entry.file_name());
        if entry.path().is_dir() {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target).map_err(|e| format!("{}: {e}", target.display()))?;
        }
    }
    Ok(())
}

/// Points links at this private repo (`gdavidson26/Lumara`, not the
/// `Lumara-…` repos) at the public Lumara-Web one. Pure, for tests.
pub fn retarget(text: &str) -> String {
    const NAME: &str = "gdavidson26/Lumara";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(NAME) {
        let after = &rest[i + NAME.len()..];
        out.push_str(&rest[..i]);
        let other_repo = after
            .chars()
            .next()
            .is_some_and(|c| c == '-' || c == '_' || c.is_ascii_alphanumeric());
        out.push_str(if other_repo { NAME } else { PUBLIC_REPO });
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retarget_changes_only_this_repo() {
        let text = "repository = \"https://github.com/gdavidson26/Lumara\"\n\
                    [report](https://github.com/gdavidson26/Lumara/security/advisories/new)\n\
                    `--repo gdavidson26/Lumara`.\n\
                    plugin: gdavidson26/Lumara-Companion-Jellyfin";
        let done = retarget(text);
        assert!(done.contains("\"https://github.com/gdavidson26/Lumara-Web\""));
        assert!(done.contains("gdavidson26/Lumara-Web/security/advisories/new"));
        assert!(done.contains("`--repo gdavidson26/Lumara-Web`"));
        assert!(done.contains("gdavidson26/Lumara-Companion-Jellyfin"));
        assert!(!done.contains("Lumara-Web-Web"));
    }

    #[test]
    fn retarget_leaves_other_text_alone() {
        assert_eq!(retarget("no links here"), "no links here");
        assert_eq!(retarget("gdavidson26/Lumara"), PUBLIC_REPO);
    }
}
