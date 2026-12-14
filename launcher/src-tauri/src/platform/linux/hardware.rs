//! Read-only fallback for native Linux. List every DRM card because its index
//! cannot tell us which one Wine selected. Kernel versions are not Mesa versions.
use crate::hardware::Hardware;
use std::{fs, path::Path};

fn describe(hardware: &mut Hardware, root: &Path, nvidia: &str) -> usize {
    if let Ok(os) = fs::read_to_string(root.join("etc/os-release"))
        && let Some(name) = os
            .lines()
            .find_map(|line| line.strip_prefix("PRETTY_NAME="))
    {
        hardware.os = name.trim_matches('"').to_owned();
    }
    let Ok(entries) = fs::read_dir(root.join("sys/class/drm")) else {
        return 0;
    };
    let mut cards = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name
            .strip_prefix("card")
            .is_some_and(|s| s.parse::<u32>().is_ok())
        {
            continue;
        }
        let device = entry.path().join("device");
        let Ok(info) = fs::read_to_string(device.join("uevent")) else {
            continue;
        };
        let field = |key: &str| info.lines().find_map(|line| line.strip_prefix(key));
        let Some(pci) = field("PCI_ID=") else {
            continue;
        };
        let Some((vendor, id)) = pci.split_once(':') else {
            continue;
        };
        if ![vendor, id]
            .iter()
            .all(|v| v.len() == 4 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            continue;
        }
        let driver = field("DRIVER=").unwrap_or("unknown");
        let version = fs::read_to_string(device.join("driver/module/version")).unwrap_or_default();
        let slot = field("PCI_SLOT_NAME=").unwrap_or_default();
        let gpu = nvidia.lines().find_map(|line| {
            let mut fields = line.split(',').map(str::trim);
            let address = fields.next()?;
            if vendor != "10DE"
                || slot.is_empty()
                || !address
                    .trim_start_matches('0')
                    .eq_ignore_ascii_case(slot.trim_start_matches('0'))
            {
                return None;
            }
            Some((
                fields.next()?,
                fields
                    .next()?
                    .parse::<usize>()
                    .ok()?
                    .checked_mul(1024 * 1024)?,
            ))
        });
        let vram = gpu
            .map(|(_, v)| v)
            .or_else(|| {
                fs::read_to_string(device.join("mem_info_vram_total"))
                    .ok()?
                    .trim()
                    .parse()
                    .ok()
            })
            .filter(|v| *v > 0);
        let label = gpu.map_or_else(
            || format!("{name} PCI {pci}"),
            |(label, _)| format!("{name} {label}"),
        );
        cards.push((
            label,
            format!("{name} kernel {driver} {}", version.trim())
                .trim_end()
                .to_owned(),
            u32::from_str_radix(vendor, 16).ok(),
            vram,
        ));
    }
    let count = cards.len();
    if let [(_, _, vendor, vram)] = cards.as_slice() {
        hardware.vendor_id = *vendor;
        hardware.vram_bytes = *vram;
    }
    if !cards.is_empty() {
        cards.sort();
        let (gpus, drivers): (Vec<_>, Vec<_>) =
            cards.into_iter().map(|(g, d, _, _)| (g, d)).unzip();
        hardware.gpu = Some(gpus.join(", "));
        hardware.driver = Some(drivers.join(", "));
    }
    count
}

#[test]
fn linux_facts_skip_connectors_and_exclude_unrelated_device_fields() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut hw = Hardware {
        gpu: None,
        vendor_id: None,
        vram_bytes: None,
        logical_cores: 4,
        os: "linux".into(),
        driver: None,
    };
    describe(&mut hw, root, "");
    assert!(hw.gpu.is_none());
    fs::create_dir(root.join("etc")).unwrap();
    fs::write(root.join("etc/os-release"), "PRETTY_NAME=\"Test Linux\"\n").unwrap();
    for name in ["card0", "card1", "card0-HDMI-A-1"] {
        let device = root.join("sys/class/drm").join(name).join("device");
        fs::create_dir_all(device.join("driver/module")).unwrap();
        fs::write(
            device.join("uevent"),
            "DRIVER=test\nPCI_ID=1002:1234\nSERIAL=private\n",
        )
        .unwrap();
        fs::write(device.join("driver/module/version"), "1.2.3\n").unwrap();
    }
    describe(&mut hw, root, "");
    assert_eq!(hw.os, "Test Linux");
    assert_eq!(hw.gpu.unwrap(), "card0 PCI 1002:1234, card1 PCI 1002:1234");
    assert_eq!(
        hw.driver.unwrap(),
        "card0 kernel test 1.2.3, card1 kernel test 1.2.3"
    );
}

#[cfg(target_os = "linux")]
fn probe() -> (Hardware, usize) {
    let mut hardware = Hardware {
        driver: None,
        gpu: None,
        vendor_id: None,
        vram_bytes: None,
        logical_cores: std::thread::available_parallelism().map_or(1, usize::from),
        os: std::env::consts::OS.to_owned(),
    };
    let root = Path::new("/");
    let mut count = describe(&mut hardware, root, "");
    if hardware.vendor_id == Some(0x10de) {
        let mut cmd = std::process::Command::new("/usr/bin/nvidia-smi");
        cmd.args([
            "--query-gpu=pci.bus_id,name,memory.total",
            "--format=csv,noheader,nounits",
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
        if let Ok(mut child) = cmd.spawn() {
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(750);
            while matches!(child.try_wait(), Ok(None)) && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            if !matches!(child.try_wait(), Ok(Some(_))) {
                let _ = child.kill();
            }
            if let Ok(out) = child.wait_with_output()
                && out.status.success()
            {
                count = describe(&mut hardware, root, &String::from_utf8_lossy(&out.stdout));
            }
        }
    }
    if let Ok(kernel) = fs::read_to_string("/proc/sys/kernel/osrelease") {
        hardware
            .os
            .push_str(&format!(" (kernel {})", kernel.trim()));
    }
    (hardware, count)
}

#[cfg(target_os = "linux")]
pub(super) fn cached() -> &'static (Hardware, usize) {
    static CACHE: std::sync::OnceLock<(Hardware, usize)> = std::sync::OnceLock::new();
    CACHE.get_or_init(probe)
}
#[cfg(target_os = "linux")]
pub fn detect() -> Hardware {
    let mut hardware = cached().0.clone();
    if let Some(primary) = detect_linux_gpus().first() {
        hardware.gpu = Some(primary.name.clone());
        hardware.vendor_id = Some(primary.vendor);
        hardware.vram_bytes = (primary.vram_bytes > 0).then_some(primary.vram_bytes as usize);
    }
    hardware
}

#[test]
fn vram_is_correlated_by_pci_address() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("sys/class/drm/card1/device");
    fs::create_dir_all(&d).unwrap();
    fs::write(
        d.join("uevent"),
        "PCI_ID=10DE:1234\nPCI_SLOT_NAME=0000:04:00.0\n",
    )
    .unwrap();
    let mut h = Hardware {
        gpu: None,
        vendor_id: None,
        vram_bytes: None,
        logical_cores: 1,
        os: String::new(),
        driver: None,
    };
    assert_eq!(
        describe(
            &mut h,
            t.path(),
            "00000000:01:00.0, Other, 1024\n00000000:04:00.0, Card, 4096"
        ),
        1
    );
    assert_eq!(h.vram_bytes, Some(4096 * 1024 * 1024));
    assert!(h.gpu.unwrap().contains("Card"));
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
