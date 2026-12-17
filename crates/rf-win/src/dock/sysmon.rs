//! Lightweight Windows system telemetry sampler (CPU, RAM, GPU VRAM, Disk C:)
//! for EasyDock's Top-Pill hover System Monitor pie charts.
//!
//! Zero external dependencies: uses `GetSystemTimes`, `GlobalMemoryStatusEx`,
//! `GetDiskFreeSpaceExW`, and DXGI `IDXGIAdapter3::QueryVideoMemoryInfo`.

use windows::Win32::Foundation::FILETIME;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
    DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter3, IDXGIFactory4,
};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::core::{Interface, PCWSTR};

/// One telemetry snapshot for the 4 pie/ring gauges.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub cpu_pct: u8,
    pub ram_pct: u8,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub gpu_pct: u8,
    pub gpu_used_gb: f32,
    pub gpu_total_gb: f32,
    pub disk_pct: u8,
    pub disk_used_gb: f32,
    pub disk_total_gb: f32,
}

impl Snapshot {
    pub fn peak_pct(self) -> u8 {
        self.cpu_pct.max(self.ram_pct).max(self.gpu_pct).max(self.disk_pct)
    }
}

/// Color-codes a usage percentage (`0..=100`) by thermal/load range (`0xRRGGBB`):
/// - `< 45%`  → Emerald Green (`#22C55E`, Cool)
/// - `45..70` → Sky Cyan (`#38BDF8`, Normal)
/// - `70..85` → Warm Amber (`#F59E0B`, Warm)
/// - `>= 85%` → Crimson Red (`#EF4444`, High)
pub fn usage_color_rgb(pct: u8) -> u32 {
    match pct {
        0..=44 => 0x22C55E,
        45..=69 => 0x38BDF8,
        70..=84 => 0xF59E0B,
        _ => 0xEF4444,
    }
}

/// Human-readable status badge label for a usage/thermal range.
pub fn usage_level_label(pct: u8) -> &'static str {
    match pct {
        0..=44 => "Cool",
        45..=69 => "Normal",
        70..=84 => "Warm",
        _ => "High",
    }
}

fn ft_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn read_cpu_times() -> Option<(u64, u64, u64)> {
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()? };
    Some((ft_u64(idle), ft_u64(kernel), ft_u64(user)))
}

fn read_memory() -> (u8, f32, f32) {
    let mut ms = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut ms) }.is_err() || ms.ullTotalPhys == 0 {
        return (0, 0.0, 0.0);
    }
    let total_gb = ms.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0);
    let used_gb = ms.ullTotalPhys.saturating_sub(ms.ullAvailPhys) as f64 / (1024.0 * 1024.0 * 1024.0);
    (ms.dwMemoryLoad.min(100) as u8, used_gb as f32, total_gb as f32)
}

fn read_disk_c() -> (u8, f32, f32) {
    let root: [u16; 4] = [b'C' as u16, b':' as u16, b'\\' as u16, 0];
    let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
    if unsafe { GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), Some(&mut avail), Some(&mut total), Some(&mut free)) }.is_err() || total == 0 {
        return (0, 0.0, 0.0);
    }
    let used = total.saturating_sub(free);
    let pct = ((used as f64 / total as f64) * 100.0).round().clamp(0.0, 100.0) as u8;
    let gb = 1024.0 * 1024.0 * 1024.0;
    (pct, (used as f64 / gb) as f32, (total as f64 / gb) as f32)
}

fn read_gpu_vram() -> (u8, f32, f32) {
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory4>() }) else {
        return (0, 0.0, 0.0);
    };
    let mut best: Option<(u8, f32, f32)> = None;
    for idx in 0..8 {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(idx) }) else {
            break;
        };
        if let Ok(desc) = unsafe { adapter.GetDesc1() } {
            if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                continue;
            }
        }
        if let Ok(adapter3) = adapter.cast::<IDXGIAdapter3>() {
            let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            if unsafe { adapter3.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info) }.is_ok() && info.Budget > 0 {
                let pct = ((info.CurrentUsage as f64 / info.Budget as f64) * 100.0).round().clamp(0.0, 100.0) as u8;
                let gb = 1024.0 * 1024.0 * 1024.0;
                let entry = (pct, (info.CurrentUsage as f64 / gb) as f32, (info.Budget as f64 / gb) as f32);
                if best.is_none_or(|b| entry.2 > b.2) {
                    best = Some(entry);
                }
            }
        }
    }
    best.unwrap_or((0, 0.0, 0.0))
}

/// Stateful CPU delta sampler combined with live RAM, GPU VRAM, and Disk C: snapshots.
#[derive(Default)]
pub struct Sampler {
    last: Option<(u64, u64, u64)>,
}

impl Sampler {
    pub fn new() -> Self {
        Self { last: read_cpu_times() }
    }

    pub fn sample(&mut self) -> Snapshot {
        let cpu_pct = if let Some(cur) = read_cpu_times() {
            let pct = if let Some(prev) = self.last {
                cpu_percent_from_deltas(
                    cur.0.saturating_sub(prev.0),
                    cur.1.saturating_sub(prev.1),
                    cur.2.saturating_sub(prev.2),
                )
            } else {
                0
            };
            self.last = Some(cur);
            pct
        } else {
            0
        };
        let (ram_pct, ram_used_gb, ram_total_gb) = read_memory();
        let (gpu_pct, gpu_used_gb, gpu_total_gb) = read_gpu_vram();
        let (disk_pct, disk_used_gb, disk_total_gb) = read_disk_c();
        Snapshot {
            cpu_pct,
            ram_pct,
            ram_used_gb,
            ram_total_gb,
            gpu_pct,
            gpu_used_gb,
            gpu_total_gb,
            disk_pct,
            disk_used_gb,
            disk_total_gb,
        }
    }
}

pub fn cpu_percent_from_deltas(idle: u64, kernel: u64, user: u64) -> u8 {
    let total = kernel.saturating_add(user);
    if total == 0 {
        return 0;
    }
    let busy = total.saturating_sub(idle);
    ((busy as f64 / total as f64) * 100.0).round().clamp(0.0, 100.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_color_and_label_follow_thermal_ranges() {
        assert_eq!(usage_color_rgb(20), 0x22C55E);
        assert_eq!(usage_level_label(20), "Cool");
        assert_eq!(usage_color_rgb(55), 0x38BDF8);
        assert_eq!(usage_level_label(55), "Normal");
        assert_eq!(usage_color_rgb(76), 0xF59E0B);
        assert_eq!(usage_level_label(76), "Warm");
        assert_eq!(usage_color_rgb(92), 0xEF4444);
        assert_eq!(usage_level_label(92), "High");
    }

    #[test]
    fn cpu_delta_computes_expected_percentage() {
        assert_eq!(cpu_percent_from_deltas(0, 0, 0), 0);
        assert_eq!(cpu_percent_from_deltas(75, 80, 20), 25);
        assert_eq!(cpu_percent_from_deltas(10, 50, 50), 90);
    }
}
