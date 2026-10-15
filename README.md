# Tendrix firmware

Rust firmware for the Tendrix ESP32-C6 devices: **Root** (soil), **Leaf** (climate), **Guard** (leak), **Stem** (valves/pump, incl. Sprout Solo mode) and the **Grove radio** on the hub.

Part of **Tendrix**. The specification, development plan and decisions are in
the main repository: [https://github.com/urwithajit9/tendrix](https://github.com/urwithajit9/tendrix) (private).

## Status

**P2-T01 done**: the workspace builds every device image for
`riscv32imac-unknown-none-elf` and CI builds them on every push.

**P2-T04 and P2-T05 in progress**: `fw-common` has the logic the devices
share, with 85 host tests —

* the button's thresholds (FW-009), the LED's precedence (FW-010), the OTA
  rollback deadline (FW-005), device identity (FW-008), the battery
  conversion (FW-004);
* the ESP-NOW frame (FW-022), what may be accepted from the air (PRO-040),
  ACK and retry (PRO-041), the unsent-reading backlog (FW-003), losing and
  refinding the coordinator (FW-021) and the pairing window (FW-020).

What still needs a device: the hardware bindings (flash via
`sequential-storage`, ADC, GPIO, the radio itself, writing an OTA
partition), and the on-board halves of both tasks — OTA rollback verified
on a board, and pairing with encrypted traffic between two of them.

## Layout

```
tendrix-firmware/
├── fw-common/   shared: roles, button, LED, OTA deadline, identity, battery
├── fw-root/     Tendrix Root    — soil, battery
├── fw-leaf/     Tendrix Leaf    — climate, battery
├── fw-guard/    Tendrix Guard   — leak, battery
├── fw-stem/     Tendrix Stem    — valves and pump, mains (+ Sprout Solo)
└── fw-radio/    Grove radio     — ESP-NOW <-> USB-serial, on the hub
```

One binary per device rather than one image with a runtime role. A Root in a
plant pot and a Stem driving mains valves have different safety stories, and
making the role configuration would turn "what may this device do?" into a
question about flash contents rather than about which image was written.

## Building

```sh
cargo build --release --workspace        # every device image, for the chip
cargo test -p fw-common --target x86_64-unknown-linux-gnu   # the logic that needs no board
```

The target, the `probe-rs` runner and the linker scripts are in
`.cargo/config.toml`, so a plain `cargo build` cross-compiles.

### The shared core is private

`tendrix-seed`, `tendrix-heartwood` and `tendrix-cambium` come from the main
repository **by tag** (`core-v0.1.0`, DEC-021) — never vendored, never edited
here. The same decision logic runs on the hub and on a Sprout Stem (DEC-012),
and two copies would be two behaviours.

That repository is private, so cargo needs credentials before it can resolve
anything.

`.cargo/config.toml` sets `net.git-fetch-with-cli = true`, because cargo's
built-in git client cannot use git's credential helper — it fails with
"failed to acquire username/password" even where `git` itself fetches
happily. With that, cargo uses the same credentials your pushes do.

If every build still prompts, store them once:

```sh
git config --global credential.helper store   # plaintext in ~/.git-credentials
# or, to keep them in memory for an hour instead:
git config --global credential.helper 'cache --timeout=3600'
```

Then the next fetch asks once and is quiet after that. A read-only
fine-grained token works as the password.

CI needs the same, as a `CORE_REPO_TOKEN` secret with read access to
`urwithajit9/tendrix`.

`Cargo.lock` is not committed yet, and should be: a flashed image wants a
reproducible dependency set. It is absent because it cannot be generated
without access to the private repository, and a lock recorded from a local
path checkout would pin the wrong source. The first authenticated build
produces the real one — commit it then.

## Flashing

```sh
cargo run --release -p fw-root           # probe-rs over the C6's built-in USB-JTAG
```

No external probe: the ESP32-C6 has USB-JTAG on the chip, which is part of
why it was chosen for bring-up.

## Stack

`esp-hal` 1.x + `embassy`, target `riscv32imac-unknown-none-elf`, `probe-rs`,
`defmt`, `micropb` (Genome). Spec: `docs/spec/04-firmware.md`,
`03-hardware.md`, `06-protocols.md` in the main repository.
