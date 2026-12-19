Before any work in this repository, know what must hold: INVARIANTS.md is imported below so its rules are already in front of you.

@INVARIANTS.md

Run `cargo clean` before each build: Cargo never prunes old artifacts, so `target/` grows until the disk is full.
