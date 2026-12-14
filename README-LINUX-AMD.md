# VODKA v0.7.0 — Linux + AMD Radeon Edition (RDNA 2 / 3 / 4 · Mesa RADV)

Native Linux + AMD Radeon port of [skuza-oss/vodka](https://github.com/skuza-oss/vodka) (synced with **v0.7.0**), built and verified for **AMD Radeon RX 9070 XT (RDNA 4 / GFX1201, 16 GB VRAM)** and universally tuned for **RDNA 2 (RX 6000), RDNA 3 (RX 7000), and RDNA 4 (RX 9000)** GPUs running **Mesa RADV + GE-Proton11-16+ + `umu-run`**.

**This repository and its release archive contain no game files, game assets, saves, caches, or proprietary SDK binaries.** Supply your own copy of the Xbox Series title and install verified runtimes (`SDL3` and `AMD FidelityFX FSR`) directly inside the launcher's **Runtimes** tab.

Both `main` and `zen3` include upstream VODKA **v0.7.0** ([`ad61e45734ef`](https://github.com/skuza-oss/vodka/commit/ad61e45734ef790fe2de3f16e425eb566e48fc2d)), merged with this fork's Linux/AMD integration.

## Highlights

- **Synced with Upstream VODKA v0.7.0**:
  - Experimental Radeon support, reflection and ray-tracing fixes, and updated shader/pipeline preparation.
  - Background save writes, improved save recovery, first-person FOV controls, a resizable F9 overlay, and keyboard/controller improvements.
  - Experimental Linux CLI helpers are available in `linux/portable/`; the native Linux launcher retains this fork's `linux/*.sh` helpers and AMD defaults.
  - **Cache upgrade:** CPU shader translations rebuild once; keep existing caches so unaffected driver pipelines can be reused. See the [v0.7.0 changelog](CHANGELOG.md#070---camera-controls-background-saves-and-experimental-radeon-support) for the full upstream changes.
- **Universal RDNA 2 / RDNA 3 / RDNA 4 Compatibility**:
  - **Smart GPU & FSR defaults**: Automatically enables `PROTON_FSR4_UPGRADE=1` (native FP8 **FSR 4.1.1**) on **RDNA 4 (RX 9060 / RX 9070 / GFX12)** while defaulting **RDNA 2 (RX 6000)** and **RDNA 3 (RX 7000)** to clean native **FSR 3.1** (avoiding FP8 software emulation overhead/stutter; manual toggle remains available in the launcher).
  - **Automatic VRAM & multi-GPU setup**: Auto-selects `Series X` (Full textures) on ≥ 11 GB VRAM cards and `Series S` on 8 GB cards, and auto-pins the discrete Radeon GPU via `VKD3D_FILTER_DEVICE_NAME` on systems with an AMD/Intel iGPU (covering RX 6600–6950, RX 7600–7900, and RX 9060–9070 PCI IDs).
  - **Smart Mesa RADV version checks**: RDNA 4 checks for Mesa 26.3.1+ BVH4 RT fixes; RDNA 2/3 validates Mesa 25.0+.
- **Native Linux Desktop Launcher (`vodka-launcher` v0.7.0)**:
  - Full Tauri 2 / GTK3 / WebKit2GTK port with all tabs (**Graphics**, **Upscaling & Frame Gen**, **Keybinds**, **Game & Paths**, **Advanced**), Linux/RADV/Proton **PC Setup**, save importer, live console + `Prepare Shaders` progress, and App Finder entry (**`GTA VI - Vodka - Linux`**).
- **Fixed Open-Mouth / Facial Deformation Glitch on AMD RADV**:
  - Dedicated SM 6.6 replacement shader [`0aa7934094794dbf.compute.hlsl`](shaders/replace/0aa7934094794dbf.compute.hlsl) (`CS_FormulaOperation`) with `groupshared` workspace cache and uniform barriers (`larpcity/larp@ac461f8`).
  - `LARP_COHERENT_VIEWS=1` (default ON) globally-coherent UAVs + `written_too` guard (`#1119`), plus partial-wave FP16 `half_sum()` on 64-lane AMD waves and Wave64→Wave32 fallback.
- **Linux / RADV Stability & Frame Pacing**:
  - `LARP_NATIVE_WAVE32=1`, RDNA native `v_fract_f32`, 4-worker texture event pool with `frame_thread()` scheduling, `LARP_LATE_MOST=512`, `LARP_TILES_AFTER_COPIES=1`, `LARP_ASYNC_COMPUTE=0` default on AMD/Wine, 64 MiB shader-compiler stacks (`LARP_WORKER_STACK_MB=64`), SEH compiler guard, Wine `MEM_MAPPED` fault filter, `LARP_FG_MIDFRAME=1` closed-loop FSR 2× FG pacer, Wayland/XWayland mouse fix (`LARP_MOUSE_RAW_THREAD=0`), and AZERTY positional input.

## Experimental allocator options

Both `main` and `zen3` include optional `LARP_ALLOCATOR_TRIM=1` and `LARP_ALLOCATOR_SPLIT=1` experiments. **Both are disabled by default and require further testing, especially during movement and traversal.** They target suspected command-buffer memory retention; neither is a confirmed cure for all VRAM growth. See the [allocator options and testing guidance](linux/README.md#experimental-command-allocator-options) for launch commands, tuning variables and current limitations.

The fork's upstream sync opens merge PRs and preserves each destination branch's history; it does not reset branches to upstream or force-push them. These local changes therefore remain through normal merges. Overlapping upstream edits can block a sync PR for conflict resolution, and a clean merge does not guarantee unchanged runtime behavior. Re-test allocator changes after relevant upstream updates; passing CI alone does not validate VRAM retention during gameplay.

## Verified RX 9070 XT Live Benchmark (v0.6.3)

Tested on **AMD Radeon RX 9070 XT (16 GB, Mesa RADV 26.3.2, GE-Proton11-17)** loading mid-game save `SARC0015` (**Series X**, Full textures, **4K `3840×2160`** output from `2560×1440` render via **FSR 4.1.1 Quality + FSR 3.1.6 2× Frame Generation**, `~9,450 draws/frame`, `11.56 GB VRAM`):
- **Base FPS / Displayed FPS**: `45.5–46.4` base FPS (**`91–93 FPS`** displayed with 2× FG)
- **Steady-state frame pacing (465 consecutive 3D frames)**: `median 21.6–21.7 ms`, `p95 23.4–23.9 ms`, `p99 24.6–25.0 ms`, `max 25.8–26.4 ms`
- **Frame-to-frame delta**: `median 0.7–0.8 ms`, `p95 2.5–3.1 ms`
- **Stalls & errors**: `0.0 ms` GPU wait, `0.0 ms` PSO wait, `0` dropped pipelines, `usable=96 refused=0` replacement shaders (including `0aa7934094794dbf`).

## Requirements (Linux / AMD)

- **GPU**: AMD Radeon RX 6000 / 7000 / 9000 series (RDNA 2 / 3 / 4 with DXR/RT; verified on **RX 9070 XT**).
- **Driver**: Mesa RADV **26.3.1+** for RDNA 4 (or **25.0+** for RDNA 2/3).
- **Proton & Runner**: `umu-launcher` (`umu-run`) and **GE-Proton11-16+** (e.g. `GE-Proton11-17` via ProtonUp-Qt or Steam `compatibilitytools.d`).
- **System Libraries (for GUI launcher)**: `webkit2gtk-4.1`, `gtk3`, `libappindicator` (standard on Arch/CachyOS/Fedora/Ubuntu).

## Quick Install

### Option A — Older v0.6.3 Prebuilt Release

The v0.7.0 upstream sync is available in source on `main`. The older archive below does not include it; use Option B to build the current version.

1. Download `vodka-v0.6.3-linux-amd.tar.gz` from the **Releases** page.
2. Extract and run the installer:
   ```bash
   tar -xzf vodka-v0.6.3-linux-amd.tar.gz
   cd vodka-v0.6.3-linux-amd
   ./linux/install.sh
   ```
3. Open your desktop app finder and launch **`GTA VI - Vodka - Linux`**.
4. In **Settings → Game & Paths**, select your folder containing `game_scarlett_master.exe`.
5. In **Runtimes**, click **Install** for **SDL3** and **AMD FidelityFX FSR** (or import your AMD-signed FSR 4 DLLs).
6. In **PC Setup**, verify everything is green, then click **Play** (or **Prepare Shaders** once to pre-warm pipelines).

### Option B — Build From Source

Install build dependencies (Arch / CachyOS example):
```bash
sudo pacman -S clang lld llvm cargo-xwin directx-shader-compiler umu-launcher webkit2gtk-4.1 gtk3 nodejs npm
rustup target add x86_64-pc-windows-msvc
```

Clone and run the one-command build + install script:
```bash
git clone --branch main https://github.com/totallynotdot/vodka-linux-amd.git
cd vodka-linux-amd
./linux/install.sh
```

### Option C — CLI Launch

```bash
./linux/setup.sh
./linux/run.sh --execute "/path/to/Grand Theft Auto VI/game/game_scarlett_master.exe"
```

## Useful In-Game Hotkeys

- `F9` — Toggle Performance Overlay (FPS, frame time, VRAM)
- `F10` — In-game Settings & Controls menu
- `Alt+Enter` — Toggle Borderless / Windowed
