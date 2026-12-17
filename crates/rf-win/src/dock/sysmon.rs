//! Lightweight Windows system telemetry sampler (CPU, RAM, GPU VRAM, Disk C:,
//! CPU & GPU Temperatures °C, and per-metric hardware specs) for EasyDock's System Monitor.
//!
//! Zero external crates and zero admin privileges required:
//! - CPU %: `GetSystemTimes` delta
//! - CPU Clock (GHz): dynamic `powrprof.dll` `CallNtPowerInformation(ProcessorInformation)`
//! - Processes / OS Threads: dynamic `kernel32.dll` `K32GetPerformanceInfo`
//! - RAM % / Used / Free / Total: `GlobalMemoryStatusEx`
//! - Disk C: % / Used / Free / Total: `GetDiskFreeSpaceExW`
//! - GPU VRAM % & Adapter Name: DXGI `IDXGIAdapter3::QueryVideoMemoryInfo` + `GetDesc1`
//! - CPU Temperature (°C): native `pdh.dll` (`\Thermal Zone Information(*)\High Precision Temperature`)
//! - GPU Temperature (°C): dynamic `nvml.dll` (`nvmlDeviceGetTemperature`), falling back to a secondary
//!   ACPI thermal zone on integrated-GPU laptops when present.

use std::ffi::c_void;

use windows::Win32::Foundation::FILETIME;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
    DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter3, IDXGIFactory4,
};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::core::{Interface, PCSTR, PCWSTR};

/// One telemetry snapshot for the System Monitor dialog.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub cpu_pct: u8,
    pub cpu_ghz: Option<f32>,
    pub cpu_max_ghz: Option<f32>,
    pub cpu_threads: u32,
    pub process_count: u32,
    pub os_thread_count: u32,
    pub ram_pct: u8,
    pub ram_used_gb: f32,
    pub ram_free_gb: f32,
    pub ram_total_gb: f32,
    pub gpu_pct: u8,
    pub gpu_used_gb: f32,
    pub gpu_total_gb: f32,
    pub gpu_name: String,
    pub disk_pct: u8,
    pub disk_used_gb: f32,
    pub disk_free_gb: f32,
    pub disk_total_gb: f32,
    /// CPU / primary ACPI thermal zone temperature in °C (`None` if no sensor exposed).
    pub cpu_temp_c: Option<f32>,
    /// Discrete GPU (NVML) or secondary ACPI thermal zone temperature in °C (`None` if unavailable).
    pub gpu_temp_c: Option<f32>,
}

impl Snapshot {
    pub fn peak_pct(&self) -> u8 {
        self.cpu_pct.max(self.ram_pct).max(self.gpu_pct).max(self.disk_pct)
    }
}

/// Color-codes a usage percentage (`0..=100`) by load range (`0xRRGGBB`):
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

/// Color-codes a temperature in °C (`0xRRGGBB`):
/// - `< 55 °C`  → Emerald Green (`#22C55E`)
/// - `55..70 °C` → Sky Cyan (`#38BDF8`)
/// - `70..85 °C` → Warm Amber (`#F59E0B`)
/// - `>= 85 °C`  → Crimson Red (`#EF4444`)
pub fn temp_color_rgb(temp_c: f32) -> u32 {
    if temp_c < 55.0 {
        0x22C55E
    } else if temp_c < 70.0 {
        0x38BDF8
    } else if temp_c < 85.0 {
        0xF59E0B
    } else {
        0xEF4444
    }
}

/// Converts Windows ACPI thermal zone value (tenths of Kelvin for High Precision, or whole Kelvin) to °C.
pub fn kelvin_reading_to_celsius(raw: f64, high_precision: bool) -> Option<f32> {
    if !raw.is_finite() || raw <= 0.0 {
        return None;
    }
    let k = if high_precision { raw / 10.0 } else { raw };
    let c = (k - 273.15) as f32;
    (c > 0.0 && c < 130.0).then_some(c)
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

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn ft_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn read_cpu_times() -> Option<(u64, u64, u64)> {
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()? };
    Some((ft_u64(idle), ft_u64(kernel), ft_u64(user)))
}

fn read_memory() -> (u8, f32, f32, f32) {
    let mut ms = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut ms) }.is_err() || ms.ullTotalPhys == 0 {
        return (0, 0.0, 0.0, 0.0);
    }
    let gb = 1024.0 * 1024.0 * 1024.0;
    let total_gb = ms.ullTotalPhys as f64 / gb;
    let free_gb = ms.ullAvailPhys as f64 / gb;
    let used_gb = ms.ullTotalPhys.saturating_sub(ms.ullAvailPhys) as f64 / gb;
    (ms.dwMemoryLoad.min(100) as u8, used_gb as f32, free_gb as f32, total_gb as f32)
}

fn read_disk_c() -> (u8, f32, f32, f32) {
    let root: [u16; 4] = [b'C' as u16, b':' as u16, b'\\' as u16, 0];
    let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
    if unsafe { GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), Some(&mut avail), Some(&mut total), Some(&mut free)) }.is_err() || total == 0 {
        return (0, 0.0, 0.0, 0.0);
    }
    let used = total.saturating_sub(free);
    let pct = ((used as f64 / total as f64) * 100.0).round().clamp(0.0, 100.0) as u8;
    let gb = 1024.0 * 1024.0 * 1024.0;
    (pct, (used as f64 / gb) as f32, (free as f64 / gb) as f32, (total as f64 / gb) as f32)
}

fn decode_utf16_z(slice: &[u16]) -> String {
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..end]).trim().to_string()
}

fn read_gpu_vram() -> (u8, f32, f32, String) {
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory4>() }) else {
        return (0, 0.0, 0.0, String::new());
    };
    let mut best: Option<(u8, f32, f32, String)> = None;
    for idx in 0..8 {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(idx) }) else {
            break;
        };
        let mut name = String::new();
        if let Ok(desc) = unsafe { adapter.GetDesc1() } {
            if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                continue;
            }
            name = decode_utf16_z(&desc.Description);
        }
        if let Ok(adapter3) = adapter.cast::<IDXGIAdapter3>() {
            let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            if unsafe { adapter3.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info) }.is_ok() && info.Budget > 0 {
                let pct = ((info.CurrentUsage as f64 / info.Budget as f64) * 100.0).round().clamp(0.0, 100.0) as u8;
                let gb = 1024.0 * 1024.0 * 1024.0;
                let entry = (pct, (info.CurrentUsage as f64 / gb) as f32, (info.Budget as f64 / gb) as f32, name);
                if best.as_ref().is_none_or(|b| entry.2 > b.2) {
                    best = Some(entry);
                }
            }
        }
    }
    best.unwrap_or_else(|| (0, 0.0, 0.0, String::new()))
}

// ---------------------------------------------------------------- dynamic CPU clock & OS perf info

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessorPowerInformation {
    number: u32,
    max_mhz: u32,
    current_mhz: u32,
    mhz_limit: u32,
    max_idle_state: u32,
    current_idle_state: u32,
}

type FnCallNtPowerInformation = unsafe extern "system" fn(i32, *const c_void, u32, *mut c_void, u32) -> i32;

struct CpuPowerReader {
    call: FnCallNtPowerInformation,
    cores: usize,
}

impl CpuPowerReader {
    fn open(cores: usize) -> Option<Self> {
        if cores == 0 {
            return None;
        }
        let dll = wide_null("powrprof.dll");
        let hmod = unsafe { LoadLibraryW(PCWSTR(dll.as_ptr())).ok()? };
        let call: FnCallNtPowerInformation =
            unsafe { std::mem::transmute(GetProcAddress(hmod, PCSTR(b"CallNtPowerInformation\0".as_ptr()))?) };
        Some(Self { call, cores })
    }

    /// Returns `(avg_current_ghz, max_ghz)`.
    fn read_ghz(&self) -> (Option<f32>, Option<f32>) {
        const PROCESSOR_INFORMATION: i32 = 11;
        let mut buf = vec![ProcessorPowerInformation::default(); self.cores];
        let bytes = (buf.len() * std::mem::size_of::<ProcessorPowerInformation>()) as u32;
        let status = unsafe {
            (self.call)(
                PROCESSOR_INFORMATION,
                std::ptr::null(),
                0,
                buf.as_mut_ptr().cast(),
                bytes,
            )
        };
        if status != 0 {
            return (None, None);
        }
        let mut sum_cur = 0u64;
        let mut max_mhz = 0u32;
        let mut count = 0u64;
        for info in &buf {
            if info.current_mhz > 0 {
                sum_cur += u64::from(info.current_mhz);
                count += 1;
            }
            max_mhz = max_mhz.max(info.max_mhz);
        }
        let cur_ghz = (count > 0).then(|| (sum_cur as f64 / count as f64 / 1000.0) as f32);
        let max_ghz = (max_mhz > 0).then(|| max_mhz as f32 / 1000.0);
        (cur_ghz, max_ghz)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PerformanceInformation {
    cb: u32,
    commit_total: usize,
    commit_limit: usize,
    commit_peak: usize,
    physical_total: usize,
    physical_available: usize,
    system_cache: usize,
    kernel_total: usize,
    kernel_paged: usize,
    kernel_nonpaged: usize,
    page_size: usize,
    handle_count: u32,
    process_count: u32,
    thread_count: u32,
}

type FnK32GetPerformanceInfo = unsafe extern "system" fn(*mut PerformanceInformation, u32) -> i32;

struct PerfInfoReader {
    get_info: FnK32GetPerformanceInfo,
}

impl PerfInfoReader {
    fn open() -> Option<Self> {
        let dll = wide_null("kernel32.dll");
        let hmod = unsafe { LoadLibraryW(PCWSTR(dll.as_ptr())).ok()? };
        let get_info: FnK32GetPerformanceInfo =
            unsafe { std::mem::transmute(GetProcAddress(hmod, PCSTR(b"K32GetPerformanceInfo\0".as_ptr()))?) };
        Some(Self { get_info })
    }

    /// Returns `(process_count, os_thread_count)`.
    fn read(&self) -> (u32, u32) {
        let mut info = PerformanceInformation {
            cb: std::mem::size_of::<PerformanceInformation>() as u32,
            ..Default::default()
        };
        if unsafe { (self.get_info)(&mut info, info.cb) } != 0 {
            (info.process_count, info.thread_count)
        } else {
            (0, 0)
        }
    }
}

// ---------------------------------------------------------------- native PDH thermal zone reader

#[repr(C)]
#[derive(Clone, Copy)]
struct PdhFmtCounterValue {
    c_status: u32,
    _pad: u32,
    double_value: f64,
}

#[repr(C)]
struct PdhFmtCounterValueItemW {
    sz_name: *mut u16,
    fmt_value: PdhFmtCounterValue,
}

const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
const PDH_MORE_DATA: u32 = 0x8000_07D2;

type FnPdhOpenQueryW = unsafe extern "system" fn(*const u16, usize, *mut *mut c_void) -> u32;
type FnPdhAddEnglishCounterW = unsafe extern "system" fn(*mut c_void, *const u16, usize, *mut *mut c_void) -> u32;
type FnPdhCollectQueryData = unsafe extern "system" fn(*mut c_void) -> u32;
type FnPdhGetFormattedCounterArrayW = unsafe extern "system" fn(*mut c_void, u32, *mut u32, *mut u32, *mut PdhFmtCounterValueItemW) -> u32;
type FnPdhCloseQuery = unsafe extern "system" fn(*mut c_void) -> u32;

struct PdhThermal {
    query: *mut c_void,
    counter: *mut c_void,
    high_precision: bool,
    collect: FnPdhCollectQueryData,
    get_array: FnPdhGetFormattedCounterArrayW,
    close: FnPdhCloseQuery,
}

impl Drop for PdhThermal {
    fn drop(&mut self) {
        if !self.query.is_null() {
            unsafe { (self.close)(self.query) };
        }
    }
}

impl PdhThermal {
    fn open() -> Option<Self> {
        let dll = wide_null("pdh.dll");
        let hmod = unsafe { LoadLibraryW(PCWSTR(dll.as_ptr())).ok()? };
        let open_q: FnPdhOpenQueryW = unsafe { std::mem::transmute(GetProcAddress(hmod, PCSTR(b"PdhOpenQueryW\0".as_ptr()))?) };
        let add_c: FnPdhAddEnglishCounterW = unsafe { std::mem::transmute(GetProcAddress(hmod, PCSTR(b"PdhAddEnglishCounterW\0".as_ptr()))?) };
        let collect: FnPdhCollectQueryData = unsafe { std::mem::transmute(GetProcAddress(hmod, PCSTR(b"PdhCollectQueryData\0".as_ptr()))?) };
        let get_array: FnPdhGetFormattedCounterArrayW =
            unsafe { std::mem::transmute(GetProcAddress(hmod, PCSTR(b"PdhGetFormattedCounterArrayW\0".as_ptr()))?) };
        let close: FnPdhCloseQuery = unsafe { std::mem::transmute(GetProcAddress(hmod, PCSTR(b"PdhCloseQuery\0".as_ptr()))?) };

        let mut query: *mut c_void = std::ptr::null_mut();
        if unsafe { open_q(std::ptr::null(), 0, &mut query) } != 0 || query.is_null() {
            return None;
        }
        let mut counter: *mut c_void = std::ptr::null_mut();
        let hp_path = wide_null(r"\Thermal Zone Information(*)\High Precision Temperature");
        let mut high_precision = true;
        if unsafe { add_c(query, hp_path.as_ptr(), 0, &mut counter) } != 0 || counter.is_null() {
            high_precision = false;
            let std_path = wide_null(r"\Thermal Zone Information(*)\Temperature");
            if unsafe { add_c(query, std_path.as_ptr(), 0, &mut counter) } != 0 || counter.is_null() {
                unsafe { close(query) };
                return None;
            }
        }
        Some(Self { query, counter, high_precision, collect, get_array, close })
    }

    /// Reads all valid ACPI thermal zones and returns `(primary_cpu_temp, secondary_zone_temp)`.
    fn read_zone_temps(&self) -> (Option<f32>, Option<f32>) {
        if unsafe { (self.collect)(self.query) } != 0 {
            return (None, None);
        }
        let mut buf_size: u32 = 0;
        let mut item_count: u32 = 0;
        let st = unsafe { (self.get_array)(self.counter, PDH_FMT_DOUBLE, &mut buf_size, &mut item_count, std::ptr::null_mut()) };
        if st != PDH_MORE_DATA || buf_size == 0 || item_count == 0 {
            return (None, None);
        }
        let mut buf = vec![0u8; buf_size as usize];
        let items_ptr = buf.as_mut_ptr().cast::<PdhFmtCounterValueItemW>();
        if unsafe { (self.get_array)(self.counter, PDH_FMT_DOUBLE, &mut buf_size, &mut item_count, items_ptr) } != 0 {
            return (None, None);
        }
        let items = unsafe { std::slice::from_raw_parts(items_ptr, item_count as usize) };
        let mut readings: Vec<f32> = Vec::new();
        for it in items {
            if it.fmt_value.c_status == 0 {
                if let Some(c) = kelvin_reading_to_celsius(it.fmt_value.double_value, self.high_precision) {
                    readings.push(c);
                }
            }
        }
        if readings.is_empty() {
            return (None, None);
        }
        // Sort descending: hottest zone is typically CPU package, second zone is secondary/iGPU/chassis.
        readings.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
        let primary = Some(readings[0]);
        let secondary = readings.get(1).copied();
        (primary, secondary)
    }
}

// ---------------------------------------------------------------- dynamic NVML GPU temperature reader

type FnNvmlInit = unsafe extern "C" fn() -> i32;
type FnNvmlDeviceGetHandleByIndex = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
type FnNvmlDeviceGetTemperature = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;

struct NvmlSensor {
    dev: *mut c_void,
    get_temp: Option<FnNvmlDeviceGetTemperature>,
}

impl NvmlSensor {
    fn open() -> Option<Self> {
        let dll = wide_null("nvml.dll");
        let hmod = unsafe { LoadLibraryW(PCWSTR(dll.as_ptr())).ok()? };
        let init: FnNvmlInit = unsafe { std::mem::transmute(GetProcAddress(hmod, PCSTR(b"nvmlInit_v2\0".as_ptr()))?) };
        let get_handle: FnNvmlDeviceGetHandleByIndex =
            unsafe { std::mem::transmute(GetProcAddress(hmod, PCSTR(b"nvmlDeviceGetHandleByIndex_v2\0".as_ptr()))?) };
        if unsafe { init() } != 0 {
            return None;
        }
        let mut dev: *mut c_void = std::ptr::null_mut();
        if unsafe { get_handle(0, &mut dev) } != 0 || dev.is_null() {
            return None;
        }
        let get_temp = unsafe { GetProcAddress(hmod, PCSTR(b"nvmlDeviceGetTemperature\0".as_ptr())).map(|f| std::mem::transmute(f)) };
        Some(Self { dev, get_temp })
    }

    fn read_temp(&self) -> Option<f32> {
        self.get_temp.and_then(|f| {
            let mut t = 0u32;
            (unsafe { f(self.dev, 0, &mut t) } == 0 && t > 0 && t < 130).then_some(t as f32)
        })
    }
}

/// Stateful CPU delta sampler combined with live RAM, GPU VRAM, Disk C:, CPU/GPU temperatures, and hardware specs.
pub struct Sampler {
    last: Option<(u64, u64, u64)>,
    cpu_threads: u32,
    cpu_power: Option<CpuPowerReader>,
    perf_info: Option<PerfInfoReader>,
    pdh: Option<PdhThermal>,
    nvml: Option<NvmlSensor>,
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

impl Sampler {
    pub fn new() -> Self {
        let cpu_threads = std::thread::available_parallelism().map_or(0, |n| n.get() as u32);
        Self {
            last: read_cpu_times(),
            cpu_threads,
            cpu_power: CpuPowerReader::open(cpu_threads as usize),
            perf_info: PerfInfoReader::open(),
            pdh: PdhThermal::open(),
            nvml: NvmlSensor::open(),
        }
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
        let (cpu_ghz, cpu_max_ghz) = self.cpu_power.as_ref().map_or((None, None), |p| p.read_ghz());
        let (process_count, os_thread_count) = self.perf_info.as_ref().map_or((0, 0), |p| p.read());
        let (ram_pct, ram_used_gb, ram_free_gb, ram_total_gb) = read_memory();
        let (gpu_pct, gpu_used_gb, gpu_total_gb, gpu_name) = read_gpu_vram();
        let (disk_pct, disk_used_gb, disk_free_gb, disk_total_gb) = read_disk_c();
        let (acpi_primary, acpi_secondary) = self.pdh.as_ref().map_or((None, None), |p| p.read_zone_temps());
        let nvml_temp = self.nvml.as_ref().and_then(|n| n.read_temp());
        let cpu_temp_c = acpi_primary;
        let gpu_temp_c = nvml_temp.or(acpi_secondary);
        Snapshot {
            cpu_pct,
            cpu_ghz,
            cpu_max_ghz,
            cpu_threads: self.cpu_threads,
            process_count,
            os_thread_count,
            ram_pct,
            ram_used_gb,
            ram_free_gb,
            ram_total_gb,
            gpu_pct,
            gpu_used_gb,
            gpu_total_gb,
            gpu_name,
            disk_pct,
            disk_used_gb,
            disk_free_gb,
            disk_total_gb,
            cpu_temp_c,
            gpu_temp_c,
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
    fn temp_conversion_and_colors_are_accurate() {
        let c = kelvin_reading_to_celsius(3252.0, true).unwrap();
        assert!((c - 52.05).abs() < 0.1);
        assert_eq!(temp_color_rgb(48.0), 0x22C55E);
        assert_eq!(temp_color_rgb(62.0), 0x38BDF8);
        assert_eq!(temp_color_rgb(78.0), 0xF59E0B);
        assert_eq!(temp_color_rgb(90.0), 0xEF4444);
        assert_eq!(kelvin_reading_to_celsius(0.0, true), None);
    }

    #[test]
    fn cpu_delta_computes_expected_percentage() {
        assert_eq!(cpu_percent_from_deltas(0, 0, 0), 0);
        assert_eq!(cpu_percent_from_deltas(75, 80, 20), 25);
        assert_eq!(cpu_percent_from_deltas(10, 50, 50), 90);
    }

    #[test]
    fn snapshot_peak_pct_tracks_highest_metric() {
        let snap = Snapshot {
            cpu_pct: 22,
            ram_pct: 68,
            gpu_pct: 14,
            disk_pct: 61,
            ..Default::default()
        };
        assert_eq!(snap.peak_pct(), 68);
    }
}
