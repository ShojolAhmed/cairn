# Cairn versioning

Use `0.<phase>.<feature>`. Start each phase at patch zero and increment
the patch once for each additional completed feature. For example, Phase 2
starts at `0.2.0`, followed by `0.2.1` and `0.2.2`. Phase 3 uses `0.3.x`.

Include the version bump in the feature commit. Keep the workspace version
in `Cargo.toml`, `package.json`, `src-tauri/tauri.conf.json`, and the Cairn
entries in `Cargo.lock` and `package-lock.json` in sync. Both Rust crates
inherit the workspace version.
