# VODKA v0.7.0 — Linux + AMD Radeon & Zen 3 Edition (RDNA 2/3/4 · Mesa RADV)

Native Linux + AMD Radeon & Zen 3 fork of [Mhyster/vodka-linux-amd](https://github.com/Mhyster/vodka-linux-amd), synced with upstream [skuza-oss/vodka](https://github.com/skuza-oss/vodka) **v0.7.0** and tuned for **AMD Radeon RDNA 2/3/4 (e.g. RX 6700 XT, RX 9070 XT)** and **AMD Zen 3 (Ryzen 5000, `znver3`)** running **Mesa RADV + GE-Proton11-16+ + `umu-run`**.

**This repository and its release archive contain no game files, game assets, saves, caches, or proprietary SDK binaries.** Supply your own copy of the Xbox Series title and install verified runtimes (`SDL3` and `AMD FidelityFX FSR`) directly inside the launcher's **Runtimes** tab.

Both `main` and `zen3` include upstream VODKA **v0.7.0** ([`ad61e45734ef`](https://github.com/skuza-oss/vodka/commit/ad61e45734ef790fe2de3f16e425eb566e48fc2d)), merged with this fork's Linux/AMD integration. Zen 3 optimizations and XeFG MFG remain enabled on `zen3`.

## Highlights

- **Native Linux Desktop Launcher (`vodka-launcher`)**: Full Tauri 2 / GTK3 / WebKit2GTK port of VODKA's GUI with all settings tabs (**Graphics**, **Upscaling & Frame Gen**, **Keybinds**, **Game & Paths**, **Advanced**), Linux/RADV/Proton **PC Setup**, multi-language UI, save importer, live `vodka.exe` console + `Prepare Shaders` progress streaming, and one-click App Finder integration (**`GTA VI - Vodka - Linux`**).
- **Fixed Open-Mouth / Facial Deformation Glitch on AMD RADV**:
  - Added dedicated SM 6.6 replacement shader [`0aa7934094794dbf.compute.hlsl`](shaders/replace/0aa7934094794dbf.compute.hlsl) (`CS_FormulaOperation`) caching the binary16 facial workspace in `groupshared` memory with uniform per-operation barriers (ported from `larpcity/larp@ac461f8`).
  - Added `LARP_COHERENT_VIEWS=1` (default ON) marking UAV heap handles globally coherent + `written_too` guard in barriered read/write compute shaders, fixing AMD RDNA WGP cross-CU L0 cache staleness (`#1119`).
  - Added partial-wave 16-bit float `half_sum()` lowering on 64-lane AMD waves + Wave64→Wave32 translation fallback.
- **Synced with Upstream VODKA v0.7.0**:
  - Experimental Radeon support, reflection and ray-tracing fixes, and updated shader/pipeline preparation.
  - Background save writes, improved save recovery, first-person FOV controls, a resizable F9 overlay, and keyboard/controller improvements.
  - Experimental Linux CLI helpers are available in `linux/portable/`; the native Linux launcher retains this fork's `linux/*.sh` helpers and AMD defaults.
  - **Cache upgrade:** CPU shader translations rebuild once; keep existing caches so unaffected driver pipelines can be reused. See the [v0.7.0 changelog](CHANGELOG.md#070---camera-controls-background-saves-and-experimental-radeon-support) for the full upstream changes.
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

## Experimental allocator options

Both `main` and `zen3` include optional `LARP_ALLOCATOR_TRIM=1` and `LARP_ALLOCATOR_SPLIT=1` experiments. **Both are disabled by default and require further testing, especially during movement and traversal.** They target suspected command-buffer memory retention; neither is a confirmed cure for all VRAM growth. See the [allocator options and testing guidance](linux/README.md#experimental-command-allocator-options) for launch commands, tuning variables and current limitations.

The fork's upstream sync opens merge PRs and preserves each destination branch's history; it does not reset branches to upstream or force-push them. These local changes therefore remain through normal merges. Overlapping upstream edits can block a sync PR for conflict resolution, and a clean merge does not guarantee unchanged runtime behavior. Re-test allocator changes after relevant upstream updates; passing CI alone does not validate VRAM retention during gameplay.

## Requirements (Linux / AMD)

- **GPU**: AMD Radeon RX 6000 / 7000 / 9000 series (RDNA 2 / 3 / 4 with DXR/RT; tested on **RX 9070 XT**).
- **Driver**: Mesa RADV **26.3.1+** (recommended for RDNA 4 RT stability).
- **Proton & Runner**: `umu-launcher` (`umu-run`) and **GE-Proton11-16+** (e.g. `GE-Proton11-17` via ProtonUp-Qt or Steam `compatibilitytools.d`).
- **System Libraries (for GUI launcher)**: `webkit2gtk-4.1`, `gtk3`, `libappindicator` (standard on Arch/CachyOS/Fedora/Ubuntu).

## Quick Install

### Option A — Existing v0.6.1 Prebuilt Release (Zen 3 / `znver3`)

The v0.7.0 upstream sync is available in source on `zen3`; no v0.7.0 Zen 3 archive has been published in this fork.
Use Option B to build the current baseline. The existing archive below is v0.6.1.

1. Download `vodka-v0.6.1-linux-amd-zen3.tar.gz` (and `SHA256SUMS.txt` to verify) from the **Releases** page. *(Prebuilt binary targets AMD Zen 3 / Ryzen 5000+ via `-C target-cpu=znver3`; for older CPUs, use Option B with `TARGET_CPU=x86-64-v3`.)*
2. Extract and run the installer:
   ```bash
   tar -xzf vodka-v0.6.1-linux-amd-zen3.tar.gz
   cd vodka-v0.6.1-linux-amd-zen3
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
git clone --branch zen3 https://github.com/totallynotdot/vodka-linux-amd.git
cd vodka-linux-amd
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

## Credits & Code Attribution

All incorporated projects are licensed under **GPL-3.0-or-later**:

- **[skuza-oss/vodka](https://github.com/skuza-oss/vodka)** — upstream VODKA compatibility layer (`v0.7.0`: experimental Radeon support, background saves, camera controls, shader/pipeline preparation and input improvements, plus the earlier streaming and memory optimizations).
- **[Mhyster/vodka-linux-amd](https://github.com/Mhyster/vodka-linux-amd)** — Linux/AMD Radeon/RADV port, native Tauri 2 / GTK3 / WebKit2GTK launcher (`launcher/`), SM 6.6 `0aa7934094794dbf.compute.hlsl` facial/mouth fix, `LARP_COHERENT_VIEWS`, `LARP_FG_MIDFRAME`, and Wine/RADV stability patches.
- **[freaky-larp](https://gitlab.com/freaky-larp-group/freaky-larp)** *(commit `a9dfd49`)* — ported `LARP_XEFG_UNLOCK_MFG`, `unlock_mfg_enabled()`, and `unlock_mfg()` in `crates/larp-gpu/src/xefg.rs` to unlock 3×/4× Intel XeFG Multi-Frame Generation and double-buffered output ring on non-Intel GPUs (XeSS SDK 3.x `libxess_fg.dll`).
- **[oneroa/larp-zen3](https://github.com/oneroa/larp-zen3)** *(commits `bfe63eb`, `43d62d5`, `d8d416d`, `3436d50`, `eb0770f`)* — ported Zen 3 performance, audio, and stability patches:
  - AVX2 32-byte `changed_runs_avx2` shadow diff in `crates/larp-gpu/src/shadow.rs` *(originally from `larp-amd`)*.
  - Zero-alloc `merge_release_ranges` / `Cow` flight `release()` in `crates/larp-gpu/src/host.rs` and zero-clone `layout` borrow in `mips::detile()` (`crates/larp-gpu/src/mips.rs`).
  - Atomic XMA `Context::set_field()` in `crates/larp-hle/src/modules/audio.rs` *(originally from `RicerBoy/DropItLikeItsHot`)*.
  - `RangeAllocator` `slot_ensure` anti-hang lock + `is_free_node` `0xFFFF` guard in `crates/larp-game/src/hooks.rs` & `apps/larp/src/hooks.rs` *(originally from `lobomfz/VIctory-xmem #466`)*.
  - Parallel-for batch-context job-pool scaling (`LARP_JOBPOOL_SCALE=4`) in `crates/larp-game/src/hooks.rs` & `apps/larp/src/jobpool.rs` *(originally from `Lumice/warp-linux`)*.
  - Release build tuning (`codegen-units = 1` in `Cargo.toml`, `TARGET_CPU=znver3` in `linux/build.sh`).
