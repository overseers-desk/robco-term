Before any work in this repository, know what must hold: INVARIANTS.md is imported below so its rules are already in front of you.

@INVARIANTS.md

Clean the workspace's own crates before each build: Cargo never prunes old artifacts, so `target/` grows until the disk is full. The copies pile up from the workspace crates, which change with every edit; the third-party dependencies change only with `Cargo.lock`, and keeping them spares a full rebuild of several hundred crates:

```bash
cargo metadata --no-deps --format-version 1 | jq -r '.packages[] | "-p", .name' | xargs cargo clean
```
