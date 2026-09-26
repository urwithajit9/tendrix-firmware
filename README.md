# Tendrix firmware

Rust firmware for the Tendrix ESP32-C6 devices: **Root** (soil), **Leaf** (climate), **Guard** (leak), **Stem** (valves/pump, incl. Sprout Solo mode) and the **Grove radio** on the hub.

Part of **Tendrix**. The specification, development plan and decisions are in
the main repository: [https://github.com/urwithajit9/tendrix](https://github.com/urwithajit9/tendrix) (private).

## Status

Not started. Phase 2 — `docs/plan/phase-2-firmware.md`. Start with **P2-T01** (workspace + CI build).

## Layout (planned)

```
tendrix-firmware/
├── fw-common/   shared: storage, identity, LED/button, OTA, ESP-NOW link
├── fw-root/     Tendrix Root
├── fw-leaf/     Tendrix Leaf
├── fw-guard/    Tendrix Guard
├── fw-stem/     Tendrix Stem (+ `solo` feature for Sprout)
└── fw-radio/    Grove radio (ESP-NOW <-> USB-serial bridge)
```

## Stack

`esp-hal` + `embassy`, target `riscv32imac-unknown-none-elf`, `probe-rs`, `defmt`, `micropb` (Genome). Spec: `docs/spec/04-firmware.md`, `03-hardware.md`, `06-protocols.md`.

## Shared code

The shared core is a git dependency on a tag of the main repository:

```toml
tendrix-seed      = { git = "https://github.com/urwithajit9/tendrix", tag = "core-v0.1.0", default-features = false }
tendrix-heartwood = { git = "https://github.com/urwithajit9/tendrix", tag = "core-v0.1.0", default-features = false }
tendrix-cambium   = { git = "https://github.com/urwithajit9/tendrix", tag = "core-v0.1.0", default-features = false }
```

The main repository is private, so Cargo needs your git credentials:
`export CARGO_NET_GIT_FETCH_WITH_CLI=true` (uses your normal `git`/`gh` login).
