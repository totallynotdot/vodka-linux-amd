# VODKA v0.6.1 — Linux + AMD Radeon & Zen 3 Edition (RDNA 2/3/4 · Mesa RADV)

Native Linux + AMD Radeon & Zen 3 fork of [Mhyster/vodka-linux-amd](https://github.com/Mhyster/vodka-linux-amd), synced with upstream [skuza-oss/vodka](https://github.com/skuza-oss/vodka) **v0.6.1** and tuned for **AMD Radeon RDNA 2/3/4 (e.g. RX 6700 XT, RX 9070 XT)** and **AMD Zen 3 (Ryzen 5000, `znver3`)** running **Mesa RADV + GE-Proton11-16+ + `umu-run`**.

**This repository and its release archive contain no game files, game assets, saves, caches, or proprietary SDK binaries.** Supply your own copy of the Xbox Series title and install verified runtimes (`SDL3` and `AMD FidelityFX FSR`) directly inside the launcher's **Runtimes** tab.

## Highlights

- **Native Linux Desktop Launcher (`vodka-launcher`)**: Full Tauri 2 / GTK3 / WebKit2GTK port of VODKA's GUI with all settings tabs (**Graphics**, **Upscaling & Frame Gen**, **Keybinds**, **Game & Paths**, **Advanced**), Linux/RADV/Proton **PC Setup**, multi-language UI, save importer, live `vodka.exe` console + `Prepare Shaders` progress streaming, and one-click App Finder integration (**`GTA VI - Vodka - Linux`**).
- **Fixed Open-Mouth / Facial Deformation Glitch on AMD RADV**:
  - Added dedicated SM 6.6 replacement shader [`0aa7934094794dbf.compute.hlsl`](shaders/replace/0aa7934094794dbf.compute.hlsl) (`CS_FormulaOperation`) caching the binary16 facial workspace in `groupshared` memory with uniform per-operation barriers (ported from `larpcity/larp@ac461f8`).
  - Added `LARP_COHERENT_VIEWS=1` (default ON) marking UAV heap handles globally coherent + `written_too` guard in barriered read/write compute shaders, fixing AMD RDNA WGP cross-CU L0 cache staleness (`#1119`).
  - Added partial-wave 16-bit float `half_sum()` lowering on 64-lane AMD waves + Wave64→Wave32 translation fallback.
- **Synced with Upstream VODKA v0.6.1**:
  - Retired the `0.6.0` nightclub local-light march shader (`6697dff15287e544.compute`) to restore nightclub lighting.
  - Adapted iPixzl's texture streaming optimizations (async texture residency paging queue, shared/ahead upload arenas, bounded upload heap reserve, pooled mip read buffers, TLSF narrow free-list search, and allocation info cache).
  - Includes `v0.6.0` rendering & memory waves: direct VRAM writes (`#5707`), GPU compute BC texture detiling (`#5479`), sparse alias-pool (`#5693`), streamed texture heap compaction (`#5691`), and Fat LTO.
- **Intel XeFG 3×/4× Multi-Frame Generation on AMD/NVIDIA** (ported from `freaky-larp`):
  - `LARP_XEFG_UNLOCK_MFG=1` (default ON; set `0` / `off` for stock 2×) applies strict byte-verified in-memory patches to XeSS SDK 3.x `libxess_fg.dll` to unlock 3×/4× MFG and a double-buffered output ring (`output_ring = 2`), with `3x`/`4x` enabled in the launcher UI.
- **Zen 3 CPU Performance & Stability Patches** (ported from `larp-zen3`):
  - AVX2 32-byte `changed_runs` shadow diff, zero-alloc `release()` flight landing, zero-clone `mips::detile()` layout borrow, and atomic XMA `Context::set_field()`.
  - Range-allocator `slot_ensure` anti-hang lock + `0xFFFF` free-node guard and parallel-for batch-context job-pool scaling (`LARP_JOBPOOL_SCALE=4`, fixing `title+0x8F67E7` crashes).
  - Release builds tuned with `lto = "fat"`, `codegen-units = 1`, and default `TARGET_CPU=znver3` in `linux/build.sh` (override with `TARGET_CPU=x86-64-v3` for portable non-Zen-3 builds).
- **RDNA 4 / RX 9070 XT Performance & Stability**:
  - Full **Series X** profile + **Full** texture quality preserved on 12–16 GB+ AMD GPUs.
  - Native **FSR 4.1.1** upscaling (`PROTON_FSR4_UPGRADE=1`) + **FSR 2× Frame Generation** (descending `4.0.1 → 3.1.6` provider fallback + sibling DLL full-path preload + closed-loop `LARP_FG_MIDFRAME=1` pacer).
  - `LARP_NATIVE_WAVE32=1` + RDNA native `v_fract_f32` + 4-worker texture event pool + `LARP_LATE_MOST=512`.
  - 1M descriptor view heap cap matching compiled replacement shaders, `LARP_TILES_AFTER_COPIES=1` sparse-tile sync, `LARP_ASYNC_COMPUTE=0` default on AMD/Wine, 64 MiB shader-compiler stacks (`LARP_WORKER_STACK_MB=64`), SEH compiler guard, Wine `MEM_MAPPED` fault filter, `LARP_TITLE_MEMORY=title`, Wayland/XWayland mouse fix (`LARP_MOUSE_RAW_THREAD=0`), and AZERTY positional input support.

## Requirements (Linux / AMD)

- **GPU**: AMD Radeon RX 6000 / 7000 / 9000 series (RDNA 2 / 3 / 4 with DXR/RT; tested on **RX 9070 XT**).
- **Driver**: Mesa RADV **26.3.1+** (recommended for RDNA 4 RT stability).
- **Proton & Runner**: `umu-launcher` (`umu-run`) and **GE-Proton11-16+** (e.g. `GE-Proton11-17` via ProtonUp-Qt or Steam `compatibilitytools.d`).
- **System Libraries (for GUI launcher)**: `webkit2gtk-4.1`, `gtk3`, `libappindicator` (standard on Arch/CachyOS/Fedora/Ubuntu).

## Quick Install

### Option A — Prebuilt Release Tarball (Fastest)

1. Download `vodka-v0.5.5-linux-amd.tar.gz` from the **Releases** page.
2. Extract and run the installer:
   ```bash
   tar -xzf vodka-v0.5.5-linux-amd.tar.gz
   cd vodka-v0.5.5-linux-amd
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
git clone https://github.com/zValiant/vodka-linux-amd-zen3.git
cd vodka-linux-amd-zen3
./linux/install.sh
```
*(For a portable non-Zen-3 build, run `TARGET_CPU=x86-64-v3 ./linux/build.sh` before `./linux/install.sh --skip-build`.)*

### Option C — CLI Launch

```bash
./linux/setup.sh
./linux/run.sh --execute "/path/to/Grand Theft Auto VI/game/game_scarlett_master.exe"
```

## Useful In-Game Hotkeys

- `F9` — Toggle Performance Overlay (FPS, frame time, VRAM)
- `F10` — In-game Settings & Controls menu
- `Alt+Enter` — Toggle Borderless / Windowed

## Credits

- **[skuza-oss/vodka](https://github.com/skuza-oss/vodka)** — upstream VODKA compatibility layer (`v0.6.1`).
- **[Mhyster/vodka-linux-amd](https://github.com/Mhyster/vodka-linux-amd)** — Linux/AMD Radeon/RADV port, native launcher, and RADV facial/coherent-views fixes.
- **[freaky-larp](https://gitlab.com/freaky-larp-group/freaky-larp)** — XeFG 3×/4× Multi-Frame Generation unlock (`LARP_XEFG_UNLOCK_MFG`).
- **[oneroa/larp-zen3](https://github.com/oneroa/larp-zen3)** — Zen 3 AVX2/zero-alloc/audio optimizations and `slot_ensure` / `jobpool` stability fixes.
