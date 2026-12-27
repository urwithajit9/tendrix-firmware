//! The site-1 Stem: two valves and the pump, a float switch, two leak pads.
//!
//! Heartwood decides; this board holds each output for as long as its lease
//! says and lets go on its own (FW-050). The rules are all in
//! `fw_common::lease`, tested on the host; this file only wires them to pins
//! and to the network.
//!
//! Wiring (plan §4; outputs numbered as in `heartwood.toml`):
//!
//! | GPIO | What                         | Reads / drives                    |
//! |------|------------------------------|-----------------------------------|
//! | 18   | output 1, valve A (dry)      | high = open, MOSFET module        |
//! | 19   | output 2, valve B (moderate) | high = open                       |
//! | 20   | output 3, pump               | high = on                         |
//! | 21   | float switch to GND          | low = water above the float       |
//! | 22   | leak pad 50, comparator DO   | low = wet                         |
//! | 23   | leak pad 51, comparator DO   | low = wet                         |
//! | 9    | BOOT button                  | hold 5 s = Hold, 1 h (FW-058)     |
//!
//! Every input fails towards "unsafe": a float wire that comes off reads
//! high (pull-up), which is "tank low"; a leak module that comes off reads
//! low (pull-down), which is "wet". Either stops water, which is the point.

use std::time::Duration;

use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::gpio::{Level, PinDriver, Pull};
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::hal::task::watchdog::{TWDTConfig, TWDTDriver};
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use fw_common::button::{Button, Press};
use fw_common::debounce::{SafetyInput, LEAK_CLEAR_MS, TANK_CLEAR_MS};
use fw_common::lease::Leases;
use fw_common::report::Report;
use fw_common::wire::{self, Reading};
use fw_idf::{Clock, Link};
use log::{info, warn};

const PUMP: u32 = 3;
const LEAK_SENSORS: [u32; 2] = [50, 51];
const LOOP: Duration = Duration::from_millis(50);

fn main() -> anyhow::Result<()> {
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    let p = Peripherals::take()?;

    // FW-052: every output driven low before anything else, the radio
    // included. Until here the pins float and the modules' gate pull-downs
    // hold them off (HW-033).
    let mut outputs = [
        PinDriver::output(p.pins.gpio18.degrade_output())?,
        PinDriver::output(p.pins.gpio19.degrade_output())?,
        PinDriver::output(p.pins.gpio20.degrade_output())?,
    ];
    for o in &mut outputs {
        o.set_low()?;
    }

    let float = PinDriver::input(p.pins.gpio21, Pull::Up)?;
    let pads = [
        PinDriver::input(p.pins.gpio22.degrade_input(), Pull::Down)?,
        PinDriver::input(p.pins.gpio23.degrade_input(), Pull::Down)?,
    ];
    let boot = PinDriver::input(p.pins.gpio9, Pull::Up)?;

    // FW-053: fed only while the lease table is consistent, so a loop that
    // stopped expiring leases ends in a reset, and a reset is outputs off.
    let mut twdt = TWDTDriver::new(
        p.twdt,
        &TWDTConfig {
            duration: Duration::from_secs(5),
            panic_on_trigger: true,
            ..Default::default()
        },
    )?;
    let mut watchdog = twdt.watch_current_task()?;

    let net = fw_idf::start(
        p.modem,
        EspSystemEventLoop::take()?,
        EspDefaultNvsPartition::take()?,
        true,
    )?;
    info!("stem {} up, outputs off", fw_idf::DEVICE);

    let clock = Clock::start();
    let mut leases = Leases::<3>::new(Some(PUMP));
    let mut tank = SafetyInput::new(TANK_CLEAR_MS);
    let mut leaks = [SafetyInput::new(LEAK_CLEAR_MS); 2];
    let mut tank_report = Report::new();
    let mut leak_reports = [Report::new(); 2];
    let mut button = Button::default();
    let mut online = false;
    let mut buf = [0u8; wire::MAX_LEN];

    loop {
        let now = clock.ms();

        // Local cut-offs first, so no command below can open into them.
        let tank_low = tank.sample(now, float.is_high());
        leases.set_tank_low(tank_low);
        let mut wet = [false; 2];
        for (i, pad) in pads.iter().enumerate() {
            if let (Some(input), Some(w)) = (leaks.get_mut(i), wet.get_mut(i)) {
                *w = input.sample(now, pad.is_low());
            }
        }
        leases.set_leak(wet.iter().any(|&w| w));

        if boot.is_low() {
            if !button.is_held() {
                button.down(now);
            }
        } else {
            match button.up(now) {
                Some(Press::Pairing | Press::FactoryReset) => {
                    warn!("hold: all outputs off for an hour");
                    leases.hold(now);
                }
                // A short press: send everything now, for whoever is
                // watching the dashboard while they test something.
                Some(Press::SendNow) => {
                    tank_report.resend();
                    leak_reports.iter_mut().for_each(Report::resend);
                }
                None => {}
            }
        }

        while let Ok(link) = net.rx.try_recv() {
            match link {
                Link::Up => {
                    online = true;
                    tank_report.resend();
                    leak_reports.iter_mut().for_each(Report::resend);
                }
                Link::Down => online = false,
                Link::Command(bytes) => {
                    let Some(c) = wire::command(&bytes) else {
                        warn!("undecodable command ignored");
                        continue;
                    };
                    let r = leases.command(now, c.seq, c.output, c.open, c.lease_s);
                    if let Some(why) = r.refused {
                        warn!("seq {} output {} refused: {why:?}", c.seq, c.output);
                    }
                    // PRO-022: the reply carries the actual state, refused or not.
                    if let Some(n) =
                        wire::ack(&mut buf, fw_idf::unix_s(), r.seq, r.output, r.is_open)
                    {
                        net.publish("ack", buf.get(..n).unwrap_or_default().to_vec());
                    }
                }
            }
        }

        leases.tick(now);
        for (o, pin) in (1..).zip(outputs.iter_mut()) {
            pin.set_level(Level::from(leases.drive(o)))?;
        }

        if online {
            // Genome has no "tank low" flag; Heartwood reads 0 % as below
            // tank_min_pct and refuses the pump (heartwood.toml).
            if tank_report.due(now, tank_low) {
                let level_pct = if tank_low { 0.0 } else { 100.0 };
                send(&net, &mut buf, Reading::Tank { level_pct });
                tank_report.sent(now, tank_low);
            }
            for ((report, &sensor), &w) in leak_reports.iter_mut().zip(&LEAK_SENSORS).zip(&wet) {
                if report.due(now, w) {
                    send(&net, &mut buf, Reading::Leak { sensor, wet: w });
                    report.sent(now, w);
                }
            }
        }

        if leases.consistent(clock.ms()) {
            watchdog.feed()?;
        }
        std::thread::sleep(LOOP);
    }
}

// shortcut: "sent" means handed to the network thread while online; a frame
// lost in a disconnect race is repeated within HEARTBEAT_MS. Upgrade if the
// hub ever needs every transition rather than the current state.
fn send(net: &fw_idf::Net, buf: &mut [u8], reading: Reading) {
    let rssi = 0; // not measured on this board
    if let Some(n) = wire::telemetry(buf, fw_idf::unix_s(), fw_idf::DEVICE, None, rssi, reading) {
        net.publish("telemetry", buf.get(..n).unwrap_or_default().to_vec());
    }
}
