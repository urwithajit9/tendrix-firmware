# CLAUDE.md — Tendrix firmware

Read the main repository first: https://github.com/urwithajit9/tendrix — `CLAUDE.md`, then `docs/spec/`,
`docs/plan/`, `docs/DECISIONS.md`. Clone it next to this one
(`../tendrix`) so you can read the spec locally.

## This repository

Rust firmware for the Tendrix ESP32-C6 devices: **Root** (soil), **Leaf** (climate), **Guard** (leak), **Stem** (valves/pump, incl. Sprout Solo mode) and the **Grove radio** on the hub.

* Plan: Phase 2 — `docs/plan/phase-2-firmware.md`. Start with **P2-T01** (workspace + CI build).
* Stack: `esp-hal` + `embassy`, target `riscv32imac-unknown-none-elf`, `probe-rs`, `defmt`, `micropb` (Genome). Spec: `docs/spec/04-firmware.md`, `03-hardware.md`, `06-protocols.md`.

## Rules (same as the main repository)

* No `Co-Authored-By`, "Generated with …" or any AI attribution in commit
  messages or PR descriptions (DEC-019). Author: the owner's GitHub account, with its private `noreply` email.
* Commit subjects mention the task ID, e.g. `P2-T06: read soil probe`.
* Spec, plan and decisions live only in the main repository: https://github.com/urwithajit9/tendrix
  (`docs/spec/`, `docs/plan/`, `docs/DECISIONS.md`). Update them there.
* Shared code (`tendrix-seed`, `tendrix-heartwood`, `tendrix-cambium`, Genome
  `.proto`) is changed only in the main repository and consumed by tag
  (`core-vX.Y.Z`). Never copy and edit it here.
* **Tests come first** (DEC-022): write the test cases from the spec
  requirements the task lists, watch them fail, then implement until they pass.
  Tests encode the requirement, not the implementation — when they disagree, the
  spec decides. Never weaken or rewrite a test to get a green build.
* Safety (`SAF-` requirements) is never weakened to make something work.

## Picking up a task

1. Open the phase file in the main repository, pick the first ⬜ 🤖 task for
   this repository whose dependencies are ✅.
2. Mark it 🔄 **in the main repository** (plan files live there), implement
   here with tests, then mark it ✅ there with its boxes ticked.
