// Platform-specific optimizations and implementations
// Based on the C++ implementation's platform abstractions
// Now using 100% safe Rust implementations!

#[cfg(all(target_os = "espidf", not(target_has_atomic = "64")))]
mod atomic_espidf;
pub mod clock;
#[cfg(target_os = "espidf")]
pub mod esp_wifi;
pub(crate) mod io_context;
#[cfg(target_os = "espidf")]
#[path = "network_espidf.rs"]
pub mod network;
#[cfg(not(target_os = "espidf"))]
pub mod network;
#[cfg(any(target_os = "espidf", test))]
mod station_lifetime;
pub mod thread;

#[cfg(all(target_os = "espidf", not(target_has_atomic = "64")))]
pub(crate) use atomic_espidf::AtomicU64;
#[cfg(any(not(target_os = "espidf"), target_has_atomic = "64"))]
pub(crate) use std::sync::atomic::AtomicU64;

// Re-export the appropriate PlatformClock for the current target
#[cfg(target_os = "espidf")]
pub use clock::EspClock as PlatformClock;
#[cfg(not(target_os = "espidf"))]
pub use clock::OptimizedClock as PlatformClock;

// Also export the safe clock for direct usage
pub use clock::SafeClock;

// Re-export EspClock when targeting ESP-IDF
#[cfg(target_os = "espidf")]
pub use clock::EspClock;

// Thread factory
pub use thread::ThreadFactory;

// Thread scheduling priority control
pub use thread::ThreadPriority;

// Network interface scanner
pub use network::scan_network_interfaces;
