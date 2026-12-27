//! The site-1 sensor board: up to seven capacitive soil probes on ADC1
//! (GPIO0–6), USB-powered, publishing `SoilReading`s on Wi-Fi.
//!
//! Which pin is which sensor, and each probe's air and water counts, come
//! from `TENDRIX_PROBES` at build time (`sensor@pin:dry:wet,…`, parsed by
//! `fw_common::soil::parse_probes`). Before the bench measures them, leave it
//! empty: the board then publishes nothing and only logs every pin's raw
//! median, which is what the calibration step reads (RUNBOOK §bench).

use std::time::Duration;

use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::adc::attenuation::DB_12;
use esp_idf_svc::hal::adc::oneshot::config::AdcChannelConfig;
use esp_idf_svc::hal::adc::oneshot::{AdcChannelDriver, AdcDriver};
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::hal::task::watchdog::{TWDTConfig, TWDTDriver};
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use fw_common::soil::{self, parse_probes, MAX_PROBES};
use fw_common::wire::{self, Reading};
use fw_idf::{Clock, Link};
use log::{error, info};

/// Samples per reading; the median rejects the ADC's occasional outlier.
const SAMPLES: usize = 15;
/// How often raw counts are logged, for calibration over the USB cable.
const LOG_EVERY_MS: u64 = 10_000;
/// How often readings are published. Soil changes over hours.
const PUBLISH_EVERY_MS: u64 = 5 * 60_000;

fn main() -> anyhow::Result<()> {
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    let p = Peripherals::take()?;

    let probes = parse_probes(option_env!("TENDRIX_PROBES").unwrap_or("")).unwrap_or_else(|e| {
        // A bad list publishes nothing rather than readings under wrong ids;
        // Cambium then has no data and waters nothing on its own.
        error!("TENDRIX_PROBES is invalid ({e:?}); publishing nothing");
        [None; MAX_PROBES]
    });

    let mut twdt = TWDTDriver::new(
        p.twdt,
        &TWDTConfig {
            duration: Duration::from_secs(10),
            panic_on_trigger: true,
            ..Default::default()
        },
    )?;
    let mut watchdog = twdt.watch_current_task()?;

    let adc = AdcDriver::new(p.adc1)?;
    let cfg = AdcChannelConfig {
        attenuation: DB_12,
        ..Default::default()
    };
    let mut ch0 = AdcChannelDriver::new(&adc, p.pins.gpio0, &cfg)?;
    let mut ch1 = AdcChannelDriver::new(&adc, p.pins.gpio1, &cfg)?;
    let mut ch2 = AdcChannelDriver::new(&adc, p.pins.gpio2, &cfg)?;
    let mut ch3 = AdcChannelDriver::new(&adc, p.pins.gpio3, &cfg)?;
    let mut ch4 = AdcChannelDriver::new(&adc, p.pins.gpio4, &cfg)?;
    let mut ch5 = AdcChannelDriver::new(&adc, p.pins.gpio5, &cfg)?;
    let mut ch6 = AdcChannelDriver::new(&adc, p.pins.gpio6, &cfg)?;

    let net = fw_idf::start(
        p.modem,
        EspSystemEventLoop::take()?,
        EspDefaultNvsPartition::take()?,
        false,
    )?;
    info!("sensor board {} up", fw_idf::DEVICE);

    let clock = Clock::start();
    let mut online = false;
    let mut last_log: Option<u64> = None;
    let mut last_publish: Option<u64> = None;
    let mut buf = [0u8; wire::MAX_LEN];

    loop {
        let now = clock.ms();
        while let Ok(link) = net.rx.try_recv() {
            match link {
                Link::Up => {
                    online = true;
                    last_publish = None;
                }
                Link::Down => online = false,
                Link::Command(_) => {}
            }
        }

        let log_due = last_log.is_none_or(|t| now.saturating_sub(t) >= LOG_EVERY_MS);
        let publish_due =
            online && last_publish.is_none_or(|t| now.saturating_sub(t) >= PUBLISH_EVERY_MS);
        if log_due || publish_due {
            // Each pin's median of SAMPLES reads; a failed read is a missing
            // sample, and too few samples is no reading at all.
            let mut medians = [None; MAX_PROBES];
            macro_rules! sample {
                ($i:literal, $ch:ident) => {{
                    let mut s = [0u16; SAMPLES];
                    let mut n = 0;
                    for slot in &mut s {
                        if let Ok(v) = adc.read_raw(&mut $ch) {
                            *slot = v;
                            n += 1;
                        }
                    }
                    if let (Some(m), Some(samples)) = (medians.get_mut($i), s.get_mut(..n)) {
                        *m = if n > SAMPLES / 2 {
                            soil::median(samples)
                        } else {
                            None
                        };
                    }
                }};
            }
            sample!(0, ch0);
            sample!(1, ch1);
            sample!(2, ch2);
            sample!(3, ch3);
            sample!(4, ch4);
            sample!(5, ch5);
            sample!(6, ch6);

            if log_due {
                info!("raw medians gpio0..6: {medians:?}");
                last_log = Some(now);
            }
            if publish_due {
                for probe in probes.iter().flatten() {
                    let raw = medians.get(usize::from(probe.adc_pin)).copied().flatten();
                    // A probe at a rail (unplugged, shorted) sends nothing:
                    // stale beats wrong (FW-031).
                    let Some(moisture_pct) = raw.and_then(|r| probe.cal.moisture_pct(r)) else {
                        continue;
                    };
                    let reading = Reading::Soil {
                        sensor: probe.sensor,
                        moisture_pct,
                    };
                    // No battery: this board runs from a USB adapter.
                    if let Some(n) = wire::telemetry(
                        &mut buf,
                        fw_idf::unix_s(),
                        fw_idf::DEVICE,
                        None,
                        0,
                        reading,
                    ) {
                        net.publish("telemetry", buf.get(..n).unwrap_or_default().to_vec());
                    }
                }
                last_publish = Some(now);
            }
        }

        watchdog.feed()?;
        std::thread::sleep(Duration::from_millis(500));
    }
}
