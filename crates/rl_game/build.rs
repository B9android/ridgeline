//! Stamps the build with the git commit it came from, so the version shown in
//! the game window (see `src/version.rs`) says exactly which code is running.
//!
//! Sets `RIDGELINE_GIT` to the short commit hash, with `-dirty` when the
//! working tree had uncommitted changes, or `unknown` when git is not
//! available (a source zip, say). `RIDGELINE_GIT` in the environment wins, for
//! packaged builds made outside a checkout.

use std::{path::PathBuf, process::Command};

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn main() {
    println!("cargo:rerun-if-env-changed=RIDGELINE_GIT");
    if let Ok(v) = std::env::var("RIDGELINE_GIT") {
        println!("cargo:rustc-env=RIDGELINE_GIT={v}");
        return;
    }

    // Rebuild the stamp when the commit moves (checkout, commit, pull) or the
    // index changes (staging, which is when most edits become visible to git).
    if let Some(dir) = git(&["rev-parse", "--absolute-git-dir"]) {
        let dir = PathBuf::from(dir);
        for f in ["HEAD", "index", "packed-refs"] {
            println!("cargo:rerun-if-changed={}", dir.join(f).display());
        }
        if let Some(head) = git(&["symbolic-ref", "-q", "HEAD"]) {
            println!("cargo:rerun-if-changed={}", dir.join(head).display());
        }
    }

    let stamp = match git(&["rev-parse", "--short=8", "HEAD"]) {
        Some(hash) if !hash.is_empty() => {
            let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
            if dirty { format!("{hash}-dirty") } else { hash }
        }
        _ => "unknown".to_string(),
    };
    println!("cargo:rustc-env=RIDGELINE_GIT={stamp}");
}
