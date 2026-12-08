//! What the site-1 boards share: their build-time identity, the clock, and
//! the network — Wi-Fi, then MQTT over mutual TLS to Vein (HUB-030).
//!
//! The network runs on its own thread and talks to the board's loop only
//! through channels, so a slow Wi-Fi join or a TLS handshake can never hold
//! up the loop that expires leases and drives the pins.

use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::modem::Modem;
use esp_idf_svc::mqtt::client::{EspMqttClient, EventPayload, MqttClientConfiguration, QoS};
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::sntp::EspSntp;
use esp_idf_svc::tls::X509;
use esp_idf_svc::wifi::{BlockingWifi, ClientConfiguration, Configuration, EspWifi};
use log::{info, warn};

// shortcut: identity, Wi-Fi password and the device key are compiled into the
// image (env vars + secrets/<device>/); move them to an NVS partition written
// by flash-device.sh when there is more than one site.
pub const SITE: &str = env!("TENDRIX_SITE");
pub const DEVICE: &str = env!("TENDRIX_DEVICE");
const SSID: &str = env!("TENDRIX_WIFI_SSID");
const PASSWORD: &str = env!("TENDRIX_WIFI_PASS");
/// e.g. `mqtts://192.168.1.10:8883`. The hub's certificate must name that
/// address (`scripts/site/make-certs.sh` puts it in the SAN).
const BROKER: &str = env!("TENDRIX_MQTT_URL");

macro_rules! secret {
    ($file:literal) => {
        concat!(
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/secrets/",
                env!("TENDRIX_DEVICE"),
                "/",
                $file
            )),
            "\0"
        )
    };
}
const CA: &str = secret!("ca.pem");
const CERT: &str = secret!("cert.pem");
const KEY: &str = secret!("key.pem");

/// `tendrix/<site>/dev/<device>/<leaf>`, as `hub_common::Topics` builds it.
#[must_use]
pub fn topic(leaf: &str) -> String {
    format!("tendrix/{SITE}/dev/{DEVICE}/{leaf}")
}

/// Milliseconds since boot. Monotonic, which is what the lease table needs;
/// wall time can jump when SNTP first syncs.
#[derive(Debug, Clone, Copy)]
pub struct Clock(Instant);

impl Clock {
    #[must_use]
    pub fn start() -> Self {
        Self(Instant::now())
    }

    #[must_use]
    pub fn ms(&self) -> u64 {
        u64::try_from(self.0.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

/// Seconds since the Unix epoch once SNTP has synced, else 0 ("unknown"),
/// never a 1970 date that would read as real.
#[must_use]
pub fn unix_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .ok()
        .filter(|&s| s > 1_700_000_000)
        .unwrap_or(0)
}

/// What the network tells the board's loop.
#[derive(Debug)]
pub enum Link {
    /// The broker took our session. Everything the hub should know is due
    /// again: it keeps nothing for us, and may itself have restarted.
    Up,
    Down,
    /// The payload of a message on our `cmd` topic.
    Command(Vec<u8>),
}

enum ToNet {
    Publish {
        leaf: &'static str,
        payload: Vec<u8>,
    },
    Connected,
}

/// The board's handle on the network thread.
#[derive(Debug)]
pub struct Net {
    tx: Sender<ToNet>,
    pub rx: Receiver<Link>,
}

impl std::fmt::Debug for ToNet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ToNet")
    }
}

impl Net {
    /// Queues a publish to `dev/<device>/<leaf>`. Returns false if the network
    /// thread is gone, which should not happen and means "not sent".
    pub fn publish(&self, leaf: &'static str, payload: Vec<u8>) -> bool {
        self.tx.send(ToNet::Publish { leaf, payload }).is_ok()
    }
}

/// Starts Wi-Fi and MQTT on their own thread. `commands`: subscribe to our
/// `cmd` topic (the Stem) or not (a sensor board).
///
/// # Errors
/// If the Wi-Fi driver cannot be created at all. Failing to *join* is not an
/// error: the thread keeps trying, and the board runs without a network.
pub fn start(
    modem: Modem<'static>,
    sys_loop: EspSystemEventLoop,
    nvs: EspDefaultNvsPartition,
    commands: bool,
) -> anyhow::Result<Net> {
    let mut wifi = BlockingWifi::wrap(EspWifi::new(modem, sys_loop.clone(), Some(nvs))?, sys_loop)?;
    wifi.set_configuration(&Configuration::Client(ClientConfiguration {
        ssid: SSID
            .try_into()
            .map_err(|_| anyhow::anyhow!("SSID too long"))?,
        password: PASSWORD
            .try_into()
            .map_err(|_| anyhow::anyhow!("Wi-Fi password too long"))?,
        ..Default::default()
    }))?;
    wifi.start()?;

    let (to_net, from_board) = channel::<ToNet>();
    let (to_board, rx) = channel::<Link>();
    let connected = to_net.clone();
    std::thread::Builder::new()
        .name("net".into())
        .stack_size(12 * 1024)
        .spawn(move || run(wifi, &from_board, connected, to_board, commands))?;
    Ok(Net { tx: to_net, rx })
}

fn run(
    mut wifi: BlockingWifi<EspWifi<'static>>,
    from_board: &Receiver<ToNet>,
    connected: Sender<ToNet>,
    to_board: Sender<Link>,
    commands: bool,
) {
    join(&mut wifi);
    // Only for the timestamps in telemetry; nothing safety-related reads it.
    let _sntp = EspSntp::new_default().inspect_err(|e| warn!("sntp: {e}"));

    let config = MqttClientConfiguration {
        client_id: Some(DEVICE),
        keep_alive_interval: Some(Duration::from_secs(30)),
        server_certificate: Some(X509::pem_until_nul(CA.as_bytes())),
        client_certificate: Some(X509::pem_until_nul(CERT.as_bytes())),
        private_key: Some(X509::pem_until_nul(KEY.as_bytes())),
        ..Default::default()
    };
    let links = to_board.clone();
    let client = EspMqttClient::new_cb(BROKER, &config, move |event| match event.payload() {
        EventPayload::Connected(_) => {
            let _ = connected.send(ToNet::Connected);
        }
        EventPayload::Disconnected => {
            let _ = links.send(Link::Down);
        }
        EventPayload::Received { topic, data, .. } => {
            if topic.is_some_and(|t| t.ends_with("/cmd")) {
                let _ = links.send(Link::Command(data.to_vec()));
            }
        }
        EventPayload::Error(e) => warn!("mqtt: {e:?}"),
        _ => {}
    });
    let mut client = match client {
        Ok(c) => c,
        Err(e) => {
            // Bad certificate material is a build mistake; the board keeps
            // running its safety loop with no network.
            warn!("mqtt client could not start: {e}");
            return;
        }
    };

    let cmd = topic("cmd");
    loop {
        match from_board.recv_timeout(Duration::from_secs(5)) {
            Ok(ToNet::Connected) => {
                info!("connected to the hub");
                // flash-device.sh's "this image works" marker, as plain text.
                println!("tendrix: ready");
                if commands {
                    if let Err(e) = client.subscribe(&cmd, QoS::AtLeastOnce) {
                        warn!("subscribe {cmd}: {e}");
                    }
                }
                let _ = to_board.send(Link::Up);
            }
            Ok(ToNet::Publish { leaf, payload }) => {
                if let Err(e) = client.enqueue(&topic(leaf), QoS::AtLeastOnce, false, &payload) {
                    warn!("publish {leaf}: {e}");
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if !wifi.is_connected().unwrap_or(false) {
                    join(&mut wifi);
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Joins the access point, retrying for as long as it takes. The MQTT client
/// reconnects by itself once the network is back.
fn join(wifi: &mut BlockingWifi<EspWifi<'static>>) {
    loop {
        match wifi.connect().and_then(|()| wifi.wait_netif_up()) {
            Ok(()) => {
                info!("wifi up");
                return;
            }
            Err(e) => {
                warn!("wifi join failed ({e}); retrying in 10 s");
                let _ = wifi.disconnect();
                std::thread::sleep(Duration::from_secs(10));
            }
        }
    }
}
