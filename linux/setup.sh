#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
# shellcheck source=/dev/null
source "$SCRIPT_DIR/common.sh"

REPO_ROOT="$(vodka_repo_root)"
vodka_load_config "$REPO_ROOT"

CHECK_ONLY=0
SKIP_D3DCOMPILER=0
SKIP_FSR=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --check) CHECK_ONLY=1; shift ;;
    --skip-d3dcompiler) SKIP_D3DCOMPILER=1; shift ;;
    --skip-fsr) SKIP_FSR=1; shift ;;
    -h|--help)
      cat <<'EOF'
Usage: linux/setup.sh [--check] [--skip-d3dcompiler] [--skip-fsr]

Prepares runtime directories, Proton prefix, native d3dcompiler_47.dll,
Win11 AppDefaults for vodka.exe (AMD FSR Frame Generation), and FSR 4 DLLs.
EOF
      exit 0
      ;;
    *) printf 'error: unknown option: %s\n' "$1" >&2; exit 1 ;;
  esac
done

GPU_VENDOR="$(vodka_detect_gpu)"
PROTON_DIR="$(vodka_find_proton || true)"
AMD_FILTER="$(vodka_detect_amd_device_filter || true)"

if [[ "$CHECK_ONLY" -eq 1 ]]; then
  printf 'VODKA Linux/AMD setup check\n'
  printf '  root:          %s\n' "$REPO_ROOT"
  printf '  data dir:      %s\n' "$LARP_LINUX_DATA"
  printf '  cache dir:     %s\n' "$LARP_LINUX_CACHE"
  printf '  wineprefix:    %s\n' "$WINEPREFIX"
  printf '  gpu:           %s%s\n' "$GPU_VENDOR" "${AMD_FILTER:+ (dGPU filter: $AMD_FILTER)}"
  printf '  proton:        %s\n' "${PROTON_DIR:-MISSING}"
  printf '  fsr4 proton:   %s\n' "$([[ -n "$PROTON_DIR" ]] && vodka_proton_has_fsr4 "$PROTON_DIR" && echo yes || echo no)"
  printf '  umu-run:       %s\n' "$(command -v umu-run || echo MISSING)"
  printf '  prefix init:   %s\n' "$([[ -f "$WINEPREFIX/pfx/system.reg" ]] && echo yes || echo no)"
  printf '  d3dcompiler:   %s\n' "$(vodka_has_old_d3dcompiler && echo outdated-2013 || (vodka_has_native_d3dcompiler && echo native-ok || echo missing))"
  printf '  vodka win11:   %s\n' "$(vodka_has_win11_appdefault "$WINEPREFIX/pfx/user.reg" vodka.exe && echo yes || echo no)"
  exit 0
fi

if ! command -v umu-run >/dev/null 2>&1; then
  printf 'error: umu-run is required (install umu-launcher).\n' >&2
  exit 1
fi
if [[ -z "$PROTON_DIR" ]]; then
  printf 'error: no compatible Proton installation found (install GE-Proton 11-16+ or set PROTONPATH).\n' >&2
  exit 1
fi

mkdir -p \
  "$LARP_LINUX_DATA/data" \
  "$LARP_LINUX_FSR_DIR" \
  "$WINEPREFIX" \
  "$LARP_LINUX_CACHE/dstorage" \
  "$LARP_LINUX_CACHE/images" \
  "$LARP_LINUX_CACHE/pipelines" \
  "$LARP_LINUX_CACHE/shaders"

export GAMEID="${GAMEID:-umu-default}"
export PROTONPATH="$PROTON_DIR"

if [[ ! -f "$WINEPREFIX/pfx/system.reg" ]]; then
  printf 'Initializing Proton prefix at %s...\n' "$WINEPREFIX"
  umu-run cmd /c exit 0
fi

if [[ "$SKIP_D3DCOMPILER" -eq 0 ]]; then
  if ! vodka_has_native_d3dcompiler; then
    printf 'Installing native Microsoft d3dcompiler_47.dll into %s/pfx...\n' "$WINEPREFIX"
    WINEPREFIX="$WINEPREFIX/pfx" winetricks -q d3dcompiler_47
  fi
fi

if ! vodka_has_win11_appdefault "$WINEPREFIX/pfx/user.reg" vodka.exe; then
  printf 'Setting Windows 11 AppDefaults for vodka.exe in %s...\n' "$WINEPREFIX"
  umu-run reg add 'HKCU\Software\Wine\AppDefaults\vodka.exe' /v Version /t REG_SZ /d win11 /f >/dev/null
fi

if [[ "$GPU_VENDOR" == "amd" && "$SKIP_FSR" -eq 0 ]]; then
  if [[ -f "$LARP_LINUX_FSR_DIR/amd_fidelityfx_loader_dx12.dll" ]]; then
    printf 'FidelityFX DLLs already present in %s (preserving existing FSR 4/3.1 DLLs).\n' "$LARP_LINUX_FSR_DIR"
  elif [[ -f "$REPO_ROOT/fsr/amd_fidelityfx_loader_dx12.dll" ]]; then
    printf 'FidelityFX DLLs bundled in %s/fsr.\n' "$REPO_ROOT"
  elif [[ -f "$HOME/.local/share/larp/fsr/amd_fidelityfx_loader_dx12.dll" ]]; then
    cp -n "$HOME/.local/share/larp/fsr/"*.dll "$LARP_LINUX_FSR_DIR/"
    printf 'Copied existing FidelityFX DLLs from ~/.local/share/larp/fsr to %s.\n' "$LARP_LINUX_FSR_DIR"
  fi
fi

printf 'VODKA Linux/AMD setup complete.\n'
