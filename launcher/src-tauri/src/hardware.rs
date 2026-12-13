use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hardware {
    pub gpu: Option<String>,
    pub vendor_id: Option<u32>,
    pub vram_bytes: Option<usize>,
    pub logical_cores: usize,
    pub os: String,
    pub platform: &'static str,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct LinuxGpu {
    pub name: String,
    pub filter_name: String,
    pub vendor: u32,
    pub device: u32,
    pub vram_bytes: u64,
    pub discrete: bool,
    pub driver_name: Option<String>,
    pub driver_info: Option<String>,
    pub driver_version: Option<(u32, u32, u32)>,
}

impl LinuxGpu {
    /// Returns true when the adapter is an AMD RDNA 4 (GFX12 / RX 9000-series) GPU
    /// with native FP8 FSR 4 hardware support.
    #[allow(dead_code)]
    pub fn is_rdna4(&self) -> bool {
        if self.vendor != 0x1002 {
            return false;
        }
        if matches!(self.device, 0x7550..=0x759f) {
            return true;
        }
        let upper = self.name.to_ascii_uppercase();
        upper.contains("GFX12") || upper.contains("9070") || upper.contains("9060") || upper.contains("RDNA 4")
    }
}

#[cfg(target_os = "linux")]
pub fn strip_radv_suffix(name: &str) -> String {
    if let Some((base, rest)) = name.rsplit_once(" (")
        && rest.ends_with(')')
        && (rest.contains("RADV") || rest.contains("AMDVLK") || rest.contains("ANV") || rest.contains("NVK"))
    {
        return base.trim().to_owned();
    }
    name.trim().to_owned()
}

#[cfg(target_os = "linux")]
fn parse_hex_u32(raw: &str) -> Option<u32> {
    let s = raw.trim();
    let hex = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    u32::from_str_radix(hex, 16).ok()
}

#[cfg(target_os = "linux")]
fn parse_semver3(raw: &str) -> Option<(u32, u32, u32)> {
    let mut parts = raw.trim().split('.');
    let a = parts.next()?.parse().ok()?;
    let b = parts.next().unwrap_or("0").parse().ok()?;
    let c = parts
        .next()
        .unwrap_or("0")
        .split(|ch: char| !ch.is_ascii_digit())
        .next()
        .unwrap_or("0")
        .parse()
        .ok()?;
    Some((a, b, c))
}

#[cfg(target_os = "linux")]
fn known_gpu_name(vendor: u32, device: u32) -> Option<&'static str> {
    match (vendor, device) {
        // RDNA 4 (Navi 48 / Navi 44)
        (0x1002, 0x7550) => Some("AMD Radeon RX 9070 XT"),
        (0x1002, 0x7551) => Some("AMD Radeon RX 9070"),
        (0x1002, 0x7552) => Some("AMD Radeon RX 9070 GRE"),
        (0x1002, 0x7590) => Some("AMD Radeon RX 9060 XT"),
        (0x1002, 0x7591) => Some("AMD Radeon RX 9060"),
        // RDNA 3 (Navi 31 / Navi 32 / Navi 33)
        (0x1002, 0x744c) => Some("AMD Radeon RX 7900 XTX / XT"),
        (0x1002, 0x7448) => Some("AMD Radeon RX 7900 GRE"),
        (0x1002, 0x747e) => Some("AMD Radeon RX 7800 XT"),
        (0x1002, 0x7470) => Some("AMD Radeon RX 7700 XT"),
        (0x1002, 0x7480) => Some("AMD Radeon RX 7600 XT / 7600"),
        (0x1002, 0x7483) => Some("AMD Radeon RX 7600M / 7600S"),
        // RDNA 2 (Navi 21 / Navi 22 / Navi 23)
        (0x1002, 0x73a5) => Some("AMD Radeon RX 6950 XT"),
        (0x1002, 0x73bf) => Some("AMD Radeon RX 6800 / 6900"),
        (0x1002, 0x73df) => Some("AMD Radeon RX 6700 XT / 6750 XT"),
        (0x1002, 0x73ff) => Some("AMD Radeon RX 6600 / 6600 XT / 6650 XT"),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn read_sysfs_vram() -> Vec<(u32, u32, u64)> {
    let mut cards = Vec::new();
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else {
        return cards;
    };
    for entry in entries.flatten() {
        let fname = entry.file_name();
        let name = fname.to_string_lossy();
        if !name.starts_with("card") || name.contains('-') {
            continue;
        }
        let dev = entry.path().join("device");
        let Some(vendor) = std::fs::read_to_string(dev.join("vendor"))
            .ok()
            .and_then(|s| parse_hex_u32(&s))
        else {
            continue;
        };
        let Some(device) = std::fs::read_to_string(dev.join("device"))
            .ok()
            .and_then(|s| parse_hex_u32(&s))
        else {
            continue;
        };
        let vram = std::fs::read_to_string(dev.join("mem_info_vram_total"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        cards.push((vendor, device, vram));
    }
    cards
}

#[cfg(target_os = "linux")]
fn parse_vulkaninfo_summary(text: &str, sysfs: &[(u32, u32, u64)]) -> Vec<LinuxGpu> {
    let mut out = Vec::new();
    let mut in_gpu = false;
    let mut name = String::new();
    let mut vendor = 0u32;
    let mut device = 0u32;
    let mut discrete = false;
    let mut is_cpu = false;
    let mut driver_name = None;
    let mut driver_info = None;
    let mut driver_version = None;

    let flush = |out: &mut Vec<LinuxGpu>,
                 in_gpu: &mut bool,
                 name: &mut String,
                 vendor: &mut u32,
                 device: &mut u32,
                 discrete: &mut bool,
                 is_cpu: &mut bool,
                 driver_name: &mut Option<String>,
                 driver_info: &mut Option<String>,
                 driver_version: &mut Option<(u32, u32, u32)>| {
        if *in_gpu && !*is_cpu && !name.is_empty() {
            let vram = sysfs
                .iter()
                .find(|(v, d, _)| *v == *vendor && *d == *device)
                .map_or(0, |(_, _, mem)| *mem);
            let filter_name = strip_radv_suffix(name);
            out.push(LinuxGpu {
                name: std::mem::take(name),
                filter_name,
                vendor: *vendor,
                device: *device,
                vram_bytes: vram,
                discrete: *discrete || vram >= (2u64 << 30),
                driver_name: driver_name.take(),
                driver_info: driver_info.take(),
                driver_version: driver_version.take(),
            });
        }
        *in_gpu = false;
        name.clear();
        *vendor = 0;
        *device = 0;
        *discrete = false;
        *is_cpu = false;
        *driver_name = None;
        *driver_info = None;
        *driver_version = None;
    };

    for raw in text.lines() {
        let trimmed = raw.trim();
        if trimmed.starts_with("GPU") && trimmed.ends_with(':') {
            flush(
                &mut out,
                &mut in_gpu,
                &mut name,
                &mut vendor,
                &mut device,
                &mut discrete,
                &mut is_cpu,
                &mut driver_name,
                &mut driver_info,
                &mut driver_version,
            );
            in_gpu = true;
            continue;
        }
        if !in_gpu {
            continue;
        }
        let Some((lhs, rhs)) = trimmed.split_once('=') else {
            continue;
        };
        let key = lhs.trim();
        let val = rhs.trim();
        match key {
            "vendorID" => {
                if let Some(v) = parse_hex_u32(val) {
                    vendor = v;
                }
            }
            "deviceID" => {
                if let Some(d) = parse_hex_u32(val) {
                    device = d;
                }
            }
            "deviceType" => {
                discrete = val.contains("DISCRETE_GPU");
                is_cpu = val.contains("CPU");
            }
            "deviceName" => {
                name = val.to_owned();
            }
            "driverName" => {
                driver_name = Some(val.to_owned());
            }
            "driverInfo" => {
                driver_info = Some(val.to_owned());
            }
            "driverVersion" => {
                driver_version = parse_semver3(val);
            }
            _ => {}
        }
    }
    flush(
        &mut out,
        &mut in_gpu,
        &mut name,
        &mut vendor,
        &mut device,
        &mut discrete,
        &mut is_cpu,
        &mut driver_name,
        &mut driver_info,
        &mut driver_version,
    );
    out
}

#[cfg(target_os = "linux")]
pub fn detect_linux_gpus() -> Vec<LinuxGpu> {
    let sysfs = read_sysfs_vram();
    let mut gpus = std::process::Command::new("vulkaninfo")
        .arg("--summary")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| parse_vulkaninfo_summary(&String::from_utf8_lossy(&o.stdout), &sysfs))
        .unwrap_or_default();

    if gpus.is_empty() {
        for (vendor, device, vram) in sysfs {
            if !matches!(vendor, 0x1002 | 0x10de | 0x8086) {
                continue;
            }
            let name = known_gpu_name(vendor, device)
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    let vendor_name = match vendor {
                        0x1002 => "AMD Radeon",
                        0x10de => "NVIDIA GeForce",
                        0x8086 => "Intel Graphics",
                        _ => "GPU",
                    };
                    format!("{vendor_name} ({vendor:04x}:{device:04x})")
                });
            gpus.push(LinuxGpu {
                filter_name: name.clone(),
                name,
                vendor,
                device,
                vram_bytes: vram,
                discrete: vram >= (2u64 << 30),
                driver_name: None,
                driver_info: None,
                driver_version: None,
            });
        }
    }

    // Prefer discrete GPUs and largest VRAM first (e.g. RX 9070 XT over Ryzen iGPU).
    gpus.sort_by(|a, b| {
        b.discrete
            .cmp(&a.discrete)
            .then_with(|| b.vram_bytes.cmp(&a.vram_bytes))
    });
    gpus
}

#[cfg(not(target_os = "linux"))]
#[allow(dead_code)]
pub fn detect_linux_gpus() -> Vec<LinuxGpu> {
    Vec::new()
}

#[cfg(target_os = "linux")]
fn linux_os_label() -> String {
    let pretty = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|text| {
            text.lines().find_map(|line| {
                let val = line.strip_prefix("PRETTY_NAME=")?;
                Some(val.trim().trim_matches('"').to_owned())
            })
        })
        .unwrap_or_else(|| "Linux".into());
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    match kernel {
        Some(k) => format!("{pretty} · {k}"),
        None => pretty,
    }
}

#[cfg(windows)]
pub fn detect() -> Hardware {
    use windows::{
        Wdk::System::SystemServices::RtlGetVersion,
        Win32::{
            Graphics::Dxgi::{
                CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
                DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE, IDXGIAdapter1, IDXGIFactory1, IDXGIFactory6,
            },
            System::SystemInformation::OSVERSIONINFOW,
        },
        core::Interface,
    };

    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // DXGI fills the adapter descriptor and ntdll fills the sized version structure.
    let adapter = unsafe {
        CreateDXGIFactory1::<IDXGIFactory1>()
            .ok()
            .and_then(|factory| {
                let preferred = factory.cast::<IDXGIFactory6>().ok();
                (0..)
                    .map_while(|index| {
                        preferred
                            .as_ref()
                            .map_or_else(
                                || factory.EnumAdapters1(index),
                                |factory| {
                                    factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(
                                        index,
                                        DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
                                    )
                                },
                            )
                            .ok()
                    })
                    .filter_map(|adapter| adapter.GetDesc1().ok())
                    .find(|desc| desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0
                        && (desc.DedicatedVideoMemory > 0 || matches!(desc.VendorId, 0x10de | 0x1002 | 0x8086)))
            })
    };
    let os = if unsafe { RtlGetVersion(&mut version) }.is_ok() {
        let name = if version.dwBuildNumber >= 22000 {
            "Windows 11"
        } else {
            "Windows"
        };
        format!(
            "{name} · {}.{}.{}",
            version.dwMajorVersion, version.dwMinorVersion, version.dwBuildNumber
        )
    } else {
        "Windows".into()
    };
    Hardware {
        gpu: adapter.as_ref().map(|desc| {
            String::from_utf16_lossy(&desc.Description)
                .trim_end_matches('\0')
                .to_owned()
        }),
        vendor_id: adapter.as_ref().map(|desc| desc.VendorId),
        vram_bytes: adapter.map(|desc| desc.DedicatedVideoMemory),
        logical_cores: std::thread::available_parallelism().map_or(1, usize::from),
        os,
        platform: std::env::consts::OS,
    }
}

#[cfg(target_os = "linux")]
pub fn detect() -> Hardware {
    let gpus = detect_linux_gpus();
    let primary = gpus.first();
    Hardware {
        gpu: primary.map(|g| g.name.clone()),
        vendor_id: primary.map(|g| g.vendor),
        vram_bytes: primary
            .filter(|g| g.vram_bytes > 0)
            .map(|g| g.vram_bytes as usize),
        logical_cores: std::thread::available_parallelism().map_or(1, usize::from),
        os: linux_os_label(),
        platform: std::env::consts::OS,
    }
}

#[cfg(all(not(windows), not(target_os = "linux")))]
pub fn detect() -> Hardware {
    Hardware {
        gpu: None,
        vendor_id: None,
        vram_bytes: None,
        logical_cores: std::thread::available_parallelism().map_or(1, usize::from),
        os: std::env::consts::OS.to_owned(),
        platform: std::env::consts::OS,
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn parses_vulkaninfo_and_prefers_discrete_gpu() {
        let sample = "\
GPU0:
\tdriverVersion      = 26.3.2
\tvendorID           = 0x1002
\tdeviceID           = 0x13c0
\tdeviceType         = PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU
\tdeviceName         = AMD Ryzen 5 9600X 6-Core Processor (RADV RAPHAEL_MENDOCINO)
\tdriverName         = radv
\tdriverInfo         = Mesa 26.3.2-arch3.1
GPU1:
\tdriverVersion      = 26.3.2
\tvendorID           = 0x1002
\tdeviceID           = 0x7550
\tdeviceType         = PHYSICAL_DEVICE_TYPE_DISCRETE_GPU
\tdeviceName         = AMD Radeon RX 9070 XT (RADV GFX1201)
\tdriverName         = radv
\tdriverInfo         = Mesa 26.3.2-arch3.1
";
        let sysfs = vec![(0x1002, 0x13c0, 512 << 20), (0x1002, 0x7550, 16 << 30)];
        let mut gpus = parse_vulkaninfo_summary(sample, &sysfs);
        gpus.sort_by(|a, b| b.discrete.cmp(&a.discrete).then_with(|| b.vram_bytes.cmp(&a.vram_bytes)));
        assert_eq!(gpus.len(), 2);
        assert_eq!(gpus[0].filter_name, "AMD Radeon RX 9070 XT");
        assert!(gpus[0].discrete);
        assert!(gpus[0].is_rdna4());
        assert!(!gpus[1].is_rdna4());
        assert_eq!(gpus[0].vram_bytes, 16 << 30);
        assert_eq!(gpus[0].driver_version, Some((26, 3, 2)));
    }

    #[test]
    fn distinguishes_rdna4_from_rdna2_and_rdna3() {
        let mk = |vendor, device, name: &str| LinuxGpu {
            name: name.into(),
            filter_name: name.into(),
            vendor,
            device,
            vram_bytes: 16 << 30,
            discrete: true,
            driver_name: Some("radv".into()),
            driver_info: None,
            driver_version: None,
        };
        assert!(mk(0x1002, 0x7550, "AMD Radeon RX 9070 XT (RADV GFX1201)").is_rdna4());
        assert!(mk(0x1002, 0x7590, "AMD Radeon RX 9060 XT (RADV GFX1200)").is_rdna4());
        assert!(!mk(0x1002, 0x744c, "AMD Radeon RX 7900 XTX (RADV NAVI31)").is_rdna4());
        assert!(!mk(0x1002, 0x747e, "AMD Radeon RX 7800 XT (RADV NAVI32)").is_rdna4());
        assert!(!mk(0x1002, 0x73bf, "AMD Radeon RX 6800 XT (RADV NAVI21)").is_rdna4());
        assert!(!mk(0x10de, 0x2684, "NVIDIA GeForce RTX 4090").is_rdna4());
    }
}
