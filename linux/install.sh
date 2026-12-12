#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd -P)"

INSTALL_DIR="${HOME}/Applications/VodkaLinux"
SKIP_BUILD=0
SKIP_SETUP=0
APP_NAME="GTA VI - Vodka - Linux"

usage() {
  cat <<'EOF'
Usage: linux/install.sh [options]

Build (if needed) and install VODKA Linux/AMD Edition + desktop App Finder entry.

Options:
  --dir <path>    Installation directory (default: ~/Applications/VodkaLinux)
  --skip-build    Skip building from source (use prebuilt binaries next to linux/)
  --skip-setup    Skip running linux/setup.sh (Proton prefix Win11 + d3dcompiler_47)
  -h, --help      Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dir) INSTALL_DIR="$2"; shift 2 ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    --skip-setup) SKIP_SETUP=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) printf 'error: unknown option: %s\n' "$1" >&2; usage >&2; exit 1 ;;
  esac
done

# Detect prebuilt release tarball vs source checkout.
HAS_PREBUILT=0
if [[ -f "$ROOT_DIR/vodka-launcher" && -f "$ROOT_DIR/vodka.exe" && -d "$ROOT_DIR/shader-replace" ]]; then
  HAS_PREBUILT=1
fi

if [[ "$HAS_PREBUILT" -eq 0 && "$SKIP_BUILD" -eq 0 ]]; then
  printf '==> Building vodka.exe and replacement shaders...\n'
  "$SCRIPT_DIR/build.sh"

  printf '==> Building native Linux launcher UI...\n'
  if [[ -f "$ROOT_DIR/launcher/package.json" ]]; then
    if command -v pnpm >/dev/null 2>&1; then
      (cd "$ROOT_DIR/launcher" && pnpm install --frozen-lockfile && pnpm run build)
    elif command -v npm >/dev/null 2>&1; then
      (cd "$ROOT_DIR/launcher" && npm install --no-package-lock && npm run build)
    else
      printf 'error: pnpm or npm is required to build launcher/src frontend.\n' >&2
      exit 1
    fi
  fi

  printf '==> Building native Linux launcher binary (Tauri 2 / GTK3 / WebKit2GTK)...\n'
  cargo build --release --manifest-path "$ROOT_DIR/launcher/src-tauri/Cargo.toml"
fi

if [[ "$HAS_PREBUILT" -eq 1 ]]; then
  LAUNCHER_BIN="$ROOT_DIR/vodka-launcher"
  VODKA_EXE="$ROOT_DIR/vodka.exe"
  SHADER_DIR="$ROOT_DIR/shader-replace"
  ICON_SRC="$ROOT_DIR/icon.png"
else
  LAUNCHER_BIN="$ROOT_DIR/launcher/src-tauri/target/release/larp-launcher"
  VODKA_EXE="$ROOT_DIR/target/x86_64-pc-windows-msvc/release/vodka.exe"
  SHADER_DIR="$ROOT_DIR/target/shader-replace"
  ICON_SRC="$ROOT_DIR/launcher/src-tauri/icons/icon.png"
fi

for req in "$LAUNCHER_BIN" "$VODKA_EXE"; do
  if [[ ! -f "$req" ]]; then
    printf 'error: missing required file: %s\n' "$req" >&2
    exit 1
  fi
done
if [[ ! -d "$SHADER_DIR" ]]; then
  printf 'error: missing compiled shader-replace directory: %s\n' "$SHADER_DIR" >&2
  exit 1
fi

printf '==> Installing bundle into %s...\n' "$INSTALL_DIR"
mkdir -p "$INSTALL_DIR/shader-replace" "$INSTALL_DIR/linux"
install -m 755 "$LAUNCHER_BIN" "$INSTALL_DIR/vodka-launcher"
install -m 755 "$VODKA_EXE" "$INSTALL_DIR/vodka.exe"
rm -rf "$INSTALL_DIR/shader-replace"
cp -a "$SHADER_DIR" "$INSTALL_DIR/shader-replace"
cp -a "$SCRIPT_DIR/." "$INSTALL_DIR/linux/"
chmod 755 "$INSTALL_DIR/linux/"*.sh
[[ -f "$ICON_SRC" ]] && install -m 644 "$ICON_SRC" "$INSTALL_DIR/icon.png"
[[ -f "$ROOT_DIR/LICENSE" ]] && install -m 644 "$ROOT_DIR/LICENSE" "$INSTALL_DIR/LICENSE"
[[ -f "$ROOT_DIR/README-LINUX-AMD.md" ]] && install -m 644 "$ROOT_DIR/README-LINUX-AMD.md" "$INSTALL_DIR/README-LINUX-AMD.md"

DESKTOP_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
DESKTOP_FILE="$DESKTOP_DIR/gta-vi-vodka-linux.desktop"
mkdir -p "$DESKTOP_DIR"
cat > "$DESKTOP_FILE" <<EOF
[Desktop Entry]
Type=Application
Version=1.0
Name=${APP_NAME}
GenericName=GTA VI Launcher (VODKA Linux/AMD)
Comment=Native Linux VODKA launcher for GTA VI on AMD Radeon / Mesa RADV (FSR 4 + Proton)
Exec=${INSTALL_DIR}/vodka-launcher
Path=${INSTALL_DIR}
Icon=${INSTALL_DIR}/icon.png
Categories=Game;
Keywords=GTA;GTA VI;Grand Theft Auto;VODKA;Larp;Proton;FSR4;AMD;
Terminal=false
StartupNotify=true
StartupWMClass=vodka-launcher
EOF
chmod 644 "$DESKTOP_FILE"

command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$DESKTOP_DIR" || true
command -v kbuildsycoca6 >/dev/null 2>&1 && QT_QPA_PLATFORM=offscreen kbuildsycoca6 --noincremental >/dev/null 2>&1 || true

if [[ "$SKIP_SETUP" -eq 0 ]]; then
  printf '==> Verifying Proton prefix (Win11 AppDefault + native d3dcompiler_47.dll)...\n'
  "$INSTALL_DIR/linux/setup.sh" || printf 'note: run %s/linux/setup.sh once GE-Proton11-16+ and umu-launcher are installed.\n' "$INSTALL_DIR"
fi

printf '\nInstalled "%s"!\n' "$APP_NAME"
printf '  App folder:    %s\n' "$INSTALL_DIR"
printf '  Desktop entry: %s\n' "$DESKTOP_FILE"
printf 'Open your app finder and search "%s", then install SDL3 & AMD FSR in the Runtimes tab.\n' "$APP_NAME"
