use serde::Serialize;
use std::num::NonZeroU64;

#[derive(Default, Serialize)]
#[repr(C)]
pub struct HardwareInfo {
    pub ram_total_bytes: u64,
    pub ram_available_bytes: u64,
    pub dedicated_vram_bytes: u64,
    pub graphics_adapters: u64,
}

impl HardwareInfo {
    pub fn sample() -> Self {
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        {
            unsafe extern "C" {
                fn avacadooh_hardware(info: *mut HardwareInfo);
            }
            let mut info = Self::default();
            // The C++ routine only writes to this struct and uses the same C layout.
            unsafe { avacadooh_hardware(&mut info) };
            info
        }

        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        Self::default()
    }

    pub fn logical_threads() -> u64 {
        std::thread::available_parallelism().map_or(1, |n| n.get() as u64)
    }

    pub fn ram_gb(&self) -> Option<u64> {
        NonZeroU64::new(self.ram_total_bytes).map(|bytes| (bytes.get() + (1 << 29)) >> 30)
    }
}

#[derive(Clone, Copy, Default)]
pub struct Compute {
    pub cpu_only: bool,
    pub threads: Option<u64>,
}

impl Compute {
    pub fn from_environment() -> Self {
        Self {
            cpu_only: std::env::var("AVACADOOH_COMPUTE").is_ok_and(|mode| mode == "cpu"),
            threads: std::env::var("AVACADOOH_NUM_THREADS")
                .ok()
                .and_then(|count| count.parse::<NonZeroU64>().ok())
                .map(|count| count.get().min(HardwareInfo::logical_threads())),
        }
    }
}
