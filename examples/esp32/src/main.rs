//! Ableton Link ESP32 Example
//!
//! Rust equivalent of the C++ Ableton Link ESP32 example.
//! Connects to WiFi, creates a Link session at 120 BPM, and blinks
//! the on-board LED (GPIO2) on every beat while printing session info.

use ableton_link_rs::link::BasicLink;
use ableton_link_rs::platform::esp_wifi::WifiStation;
use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::gpio::*;
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::io::vfs::MountedEventfs;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::wifi::{BlockingWifi, ClientConfiguration, Configuration, EspWifi};
use log::*;
use std::thread;
use std::time::{Duration, Instant};

// ── WiFi credentials ────────────────────────────────────────────────
// Change these to match your network, or set the environment variables
// WIFI_SSID / WIFI_PASS at compile time via `env!()` if you prefer.
const WIFI_SSID: &str = "your-ssid";
const WIFI_PASS: &str = "your-password";

// ── Link parameters ─────────────────────────────────────────────────
const DEFAULT_TEMPO: f64 = 120.0;
const QUANTUM: f64 = 4.0;

fn main() -> anyhow::Result<()> {
    // ── 1. ESP-IDF early init ───────────────────────────────────────
    // Patch libc functions required by the Rust runtime on ESP-IDF.
    esp_idf_svc::sys::link_patches();
    // Set up the ESP-IDF logger so `log::info!()` etc. appear on the
    // serial monitor.
    esp_idf_svc::log::EspLogger::initialize_default();

    info!("=== Ableton Link ESP32 Example ===");

    // ── 2. Peripherals & system services ────────────────────────────
    let peripherals = Peripherals::take()?;
    let sysloop = EspSystemEventLoop::take()?;
    let nvs = EspDefaultNvsPartition::take()?;

    // Configure GPIO2 (on-board LED on most ESP32 dev-kits) as output.
    let mut led = PinDriver::output(peripherals.pins.gpio2)?;
    led.set_low()?;

    // ── 3. WiFi ─────────────────────────────────────────────────────
    info!("Connecting to WiFi SSID: {}", WIFI_SSID);
    let mut wifi = BlockingWifi::wrap(
        EspWifi::new(peripherals.modem, sysloop.clone(), Some(nvs))?,
        sysloop.clone(),
    )?;

    wifi.set_configuration(&Configuration::Client(ClientConfiguration {
        ssid: WIFI_SSID.try_into().unwrap(),
        password: WIFI_PASS.try_into().unwrap(),
        ..Default::default()
    }))?;

    wifi.start()?;
    // Both Tokio runtimes use ESP-IDF eventfd for Mio readiness wakeups.
    let _eventfs = MountedEventfs::mount(4)?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()?;

    loop {
        let connect = (|| {
            if !wifi.is_connected()? {
                wifi.connect()?;
            }
            wifi.wait_netif_up()
        })();
        if let Err(error) = connect {
            warn!("Wi-Fi not ready: {error}; retrying");
            thread::sleep(Duration::from_secs(1));
            continue;
        }

        let netif = wifi.wifi().sta_netif();
        let station = match WifiStation::attach(netif, &sysloop) {
            Ok(station) => station,
            Err(error) if error.kind() == std::io::ErrorKind::AddrNotAvailable => {
                thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        let mut link = match rt.block_on(BasicLink::new(DEFAULT_TEMPO)) {
            Ok(link) => link,
            Err(_) if !station.is_current() => continue,
            Err(error) => return Err(error.into()),
        };
        rt.block_on(link.enable());
        info!("Link enabled at {DEFAULT_TEMPO:.0} BPM");

        let mut report_at = Instant::now();
        while station.is_current() {
            let state = link.capture_app_session_state();
            let time = link.clock().micros();
            let phase = state.phase_at_time(time, QUANTUM);

            if phase < 0.1 {
                led.set_high()?;
            } else {
                led.set_low()?;
            }
            let now = Instant::now();
            if now >= report_at {
                info!(
                    "peers: {} | tempo: {:.1} BPM | beat: {:.2} | phase: {:.2}",
                    link.num_peers(),
                    state.tempo(),
                    state.beat_at_time(time, QUANTUM),
                    phase,
                );
                report_at = now + Duration::from_secs(1);
            }
            thread::sleep(Duration::from_millis(10));
        }
        led.set_low()?;
        rt.block_on(link.disable());
        info!("Wi-Fi station changed; restarting Link discovery");
    }
}
