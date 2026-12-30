//! Run the real WebKit compiler on the main thread in a separate process.
#![cfg(target_os = "macos")]

use floe::filter::{Filter, Policy};
use std::process::Command;

#[test]
fn webkit_compiles_bundled_paused_and_disabled_lists() {
    let dir = tempfile::tempdir().unwrap();
    let filter = Filter::default();
    let mut policy = Policy::default();
    let mut swift = Command::new("xcrun");
    swift
        .args(["swift", "tools/macos-rules.swift"])
        .arg(dir.path());
    for name in ["default", "paused", "disabled"] {
        let path = dir.path().join(name);
        std::fs::write(&path, filter.webkit_policy(&policy)).unwrap();
        swift.arg(path);
        policy
            .paused
            .extend(["news.example".into(), "[::1]".into()]);
        policy.enabled = name != "paused";
    }
    assert!(swift.status().unwrap().success());
}
