#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
# shellcheck source=/dev/null
source "$SCRIPT_DIR/common.sh"

REPO_ROOT="$(vodka_repo_root)"
vodka_load_config "$REPO_ROOT"

DRY_RUN=0
RUN_SETUP=0
NO_TAIL=0
PRINT_ENV=0
PROFILE="release"
SUBCMD="run"
GAME_ARG=""
PASS_ARGS=()

usage() {
  cat <<'EOF'
Usage: linux/run.sh [options] [game_exe_or_dir] [-- extra vodka args...]

Launch an Xbox Series title via vodka.exe inside Proton (umu-run) on Linux + AMD RADV.

Options:
  --dry-run                Prepare without passing --execute to vodka.exe
  --prepare-shaders        Run vodka.exe prepare-shaders <game_dir> --pipelines
  --setup                  Run linux/setup.sh before launching
  --profile <name>         Binary profile: release (default), diag, or tracy
  --gpu <auto|nvidia|amd>  Override GPU vendor detection
  --no-tail                Do not stream play.log to stdout while running
  --print-env              Print resolved environment and command, then exit
  -h, --help               Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run) DRY_RUN=1; shift ;;
    --execute) DRY_RUN=0; shift ;;
    --prepare-shaders) SUBCMD="prepare-shaders"; shift ;;
    --setup) RUN_SETUP=1; shift ;;
    --profile) PROFILE="$2"; shift 2 ;;
    --gpu) export LARP_LINUX_GPU="$2"; shift 2 ;;
    --no-tail) NO_TAIL=1; shift ;;
    --print-env) PRINT_ENV=1; shift ;;
    -h|--help) usage; exit 0 ;;
    --) shift; PASS_ARGS+=("--" "$@"); break ;;
    -*) PASS_ARGS+=("$1"); shift ;;
    *)
      if [[ -z "$GAME_ARG" ]]; then GAME_ARG="$1"; else PASS_ARGS+=("$1"); fi
      shift
      ;;
  esac
done

if [[ "$RUN_SETUP" -eq 1 && "$PRINT_ENV" -eq 0 ]]; then
  "$SCRIPT_DIR/setup.sh"
fi

if [[ "$PRINT_ENV" -eq 0 ]] && ! command -v umu-run >/dev/null 2>&1; then
  printf 'error: umu-run is required (install umu-launcher).\n' >&2
  exit 1
fi

GAME_INPUT="${GAME_ARG:-${LARP_GAME_EXE:-}}"
if [[ -z "$GAME_INPUT" ]]; then
  printf 'error: no game executable or folder specified.\n' >&2
  exit 1
fi

if [[ -d "$GAME_INPUT" ]]; then
  if [[ -f "$GAME_INPUT/game_scarlett_master.exe" ]]; then
    GAME_EXE="$GAME_INPUT/game_scarlett_master.exe"
  elif [[ -f "$GAME_INPUT/game/game_scarlett_master.exe" ]]; then
    GAME_EXE="$GAME_INPUT/game/game_scarlett_master.exe"
  else
    printf 'error: could not find game_scarlett_master.exe inside "%s".\n' "$GAME_INPUT" >&2
    exit 1
  fi
else
  GAME_EXE="$GAME_INPUT"
fi
GAME_EXE="$(vodka_abspath "$GAME_EXE")"
GAME_DIR="$(dirname "$GAME_EXE")"

VODKA_EXE="$REPO_ROOT/target/x86_64-pc-windows-msvc/$PROFILE/vodka.exe"
if [[ ! -f "$VODKA_EXE" && -f "$REPO_ROOT/vodka.exe" ]]; then
  VODKA_EXE="$REPO_ROOT/vodka.exe"
elif [[ ! -f "$VODKA_EXE" && -f "$REPO_ROOT/bin/vodka.exe" ]]; then
  VODKA_EXE="$REPO_ROOT/bin/vodka.exe"
fi
if [[ ! -f "$VODKA_EXE" ]]; then
  printf 'error: vodka.exe not found (build with linux/build.sh first).\n' >&2
  exit 1
fi

PROTON_DIR="$(vodka_find_proton || true)"
if [[ -z "$PROTON_DIR" ]]; then
  printf 'error: no compatible Proton found. Install GE-Proton 11-16+ or set PROTONPATH.\n' >&2
  exit 1
fi

GPU_VENDOR="$(vodka_detect_gpu)"
export GAMEID="${GAMEID:-umu-default}"
export PROTONPATH="$PROTON_DIR"

_blobs_lower="${LARP_PIPELINE_BLOBS:-1}"
_blobs_lower="${_blobs_lower,,}"
if [[ "$_blobs_lower" != "0" && "$_blobs_lower" != "off" ]]; then
  export VKD3D_CONFIG="${VKD3D_CONFIG:-pipeline_library_app_cache}"
fi

export LARP_CACHE_DIR="${LARP_CACHE_DIR:-$(vodka_to_wine_path "$LARP_LINUX_CACHE")}"
export LARP_DATA_DIR="${LARP_DATA_DIR:-$(vodka_to_wine_path "$LARP_LINUX_DATA/data")}"

SHADER_REPLACE_DIR=""
for cand in "$REPO_ROOT/target/shader-replace" "$REPO_ROOT/shader-replace" "$REPO_ROOT/bin/shader-replace"; do
  if [[ -d "$cand" ]]; then
    SHADER_REPLACE_DIR="$cand"
    break
  fi
done
if [[ -n "$SHADER_REPLACE_DIR" && -z "${LARP_SHADER_REPLACE:-}" ]]; then
  export LARP_SHADER_REPLACE
  LARP_SHADER_REPLACE="$(vodka_to_wine_path "$SHADER_REPLACE_DIR")"
fi

export LARP_FRAME_RATE="${LARP_FRAME_RATE:-60}"
export LARP_TITLE_MEMORY="${LARP_TITLE_MEMORY:-title}"

if [[ "$GPU_VENDOR" == "amd" ]]; then
  export AMD_VULKAN_ICD="${AMD_VULKAN_ICD:-RADV}"
  AMD_FILTER="$(vodka_detect_amd_device_filter || true)"
  if [[ -n "$AMD_FILTER" ]]; then
    export VKD3D_FILTER_DEVICE_NAME="$AMD_FILTER"
  fi
  if vodka_proton_has_fsr4 "$PROTON_DIR" && vodka_is_rdna4; then
    export PROTON_FSR4_UPGRADE="${PROTON_FSR4_UPGRADE:-1}"
  fi
  if [[ -z "${LARP_FSR_PATH:-}" ]]; then
    for fsr_cand in "$REPO_ROOT/fsr" "$REPO_ROOT/bin/fsr" "$LARP_LINUX_FSR_DIR" "$HOME/.local/share/larp/fsr"; do
      if [[ -f "$fsr_cand/amd_fidelityfx_loader_dx12.dll" ]]; then
        export LARP_FSR_PATH
        LARP_FSR_PATH="$(vodka_to_wine_path "$fsr_cand")"
        break
      fi
    done
  fi
  if [[ "${LARP_RADV_TRANSFER_QUEUE:-1}" == "1" ]]; then
    case ",${RADV_EXPERIMENTAL:-}," in
      *,transfer_queue,*) ;;
      ,,) export RADV_EXPERIMENTAL="transfer_queue" ;;
      *) export RADV_EXPERIMENTAL="${RADV_EXPERIMENTAL},transfer_queue" ;;
    esac
  fi
  if [[ -n "${LARP_FSR_PATH:-}" ]]; then
    export LARP_UPSCALER="${LARP_UPSCALER:-fsr}"
    export LARP_UPSCALER_SCALE="${LARP_UPSCALER_SCALE:-quality}"
  fi
fi

PV_RW="$(vodka_collect_pv_paths "$REPO_ROOT" "$GAME_DIR" "$LARP_LINUX_DATA" "$LARP_LINUX_CACHE" "$WINEPREFIX")"
if [[ -n "$PV_RW" ]]; then
  export PRESSURE_VESSEL_FILESYSTEMS_RW="$PV_RW"
fi

VODKA_EXE_WIN="$(vodka_to_wine_path "$VODKA_EXE")"
GAME_EXE_WIN="$(vodka_to_wine_path "$GAME_EXE")"
GAME_DIR_WIN="$(vodka_to_wine_path "$GAME_DIR")"
LOG_WIN="$(vodka_to_wine_path "$LARP_LINUX_LOG")"

if [[ "$SUBCMD" == "prepare-shaders" ]]; then
  RUN_ARGS=("prepare-shaders" "$GAME_DIR_WIN" "--pipelines" "${PASS_ARGS[@]}")
else
  RUN_ARGS=("run" "$GAME_EXE_WIN")
  if [[ "$DRY_RUN" -eq 0 ]]; then
    RUN_ARGS+=("--execute")
  fi
  RUN_ARGS+=("${PASS_ARGS[@]}")
fi

if [[ "$PRINT_ENV" -eq 1 ]]; then
  cat <<EOF
GPU vendor:               $GPU_VENDOR
VKD3D_FILTER_DEVICE_NAME: ${VKD3D_FILTER_DEVICE_NAME:-}
PROTONPATH:               $PROTONPATH
WINEPREFIX:               $WINEPREFIX
PROTON_FSR4_UPGRADE:      ${PROTON_FSR4_UPGRADE:-}
RADV_EXPERIMENTAL:        ${RADV_EXPERIMENTAL:-}
VKD3D_CONFIG:             ${VKD3D_CONFIG:-}
LARP_CACHE_DIR:           $LARP_CACHE_DIR
LARP_DATA_DIR:            $LARP_DATA_DIR
LARP_SHADER_REPLACE:      ${LARP_SHADER_REPLACE:-}
LARP_FSR_PATH:            ${LARP_FSR_PATH:-}
LARP_UPSCALER:            ${LARP_UPSCALER:-}
LARP_UPSCALER_SCALE:      ${LARP_UPSCALER_SCALE:-}
VODKA_EXE_WIN:            $VODKA_EXE_WIN
GAME_EXE_WIN:             $GAME_EXE_WIN
LOG_WIN:                  $LOG_WIN
EOF
  exit 0
fi

mkdir -p "$(dirname "$LARP_LINUX_LOG")" "$LARP_LINUX_DATA/data" "$LARP_LINUX_CACHE"
: > "$LARP_LINUX_LOG"

# Ensure Wine reports Windows 11 to vodka.exe so AMD FSR Frame Generation starts.
if [[ "$DRY_RUN" -eq 0 && "$GPU_VENDOR" == "amd" && -n "${LARP_FSR_PATH:-}" && "${LARP_WIN11:-1}" != "0" ]] \
    && ! vodka_has_win11_appdefault "$WINEPREFIX/pfx/user.reg" vodka.exe; then
  printf 'Reporting Windows 11 to vodka.exe for AMD FSR Frame Generation...\n'
  umu-run reg add 'HKCU\Software\Wine\AppDefaults\vodka.exe' /v Version /t REG_SZ /d win11 /f >/dev/null 2>&1 || true
fi

BATCH_ARGS=()
for arg in "${RUN_ARGS[@]}"; do
  if [[ "$arg" == *[[:space:]]* ]]; then
    BATCH_ARGS+=("\"$arg\"")
  else
    BATCH_ARGS+=("$arg")
  fi
done

BATCH_FILE="$(mktemp -p "$LARP_LINUX_CACHE" vodka-launch.XXXXXX.cmd)"
BATCH_WIN="$(vodka_to_wine_path "$BATCH_FILE")"

cat > "$BATCH_FILE" <<EOF
@echo off
"$VODKA_EXE_WIN" ${BATCH_ARGS[*]} > "$LOG_WIN" 2>&1
set VODKA_RC=%ERRORLEVEL%
echo [vodka exited with code %VODKA_RC%] >> "$LOG_WIN"
exit /b %VODKA_RC%
EOF

TAIL_PID=""
cleanup() {
  vodka_inhibit_idle_stop
  if [[ -n "$TAIL_PID" ]]; then
    kill "$TAIL_PID" 2>/dev/null || true
    wait "$TAIL_PID" 2>/dev/null || true
  fi
  rm -f "$BATCH_FILE"
}
trap cleanup EXIT

if [[ "$NO_TAIL" -eq 0 ]]; then
  tail -n +1 -f "$LARP_LINUX_LOG" &
  TAIL_PID=$!
fi

if [[ "$DRY_RUN" -eq 0 ]]; then
  vodka_inhibit_idle_start || true
fi

set +e
umu-run cmd /c "$BATCH_WIN"
UMU_RC=$?
set -e

sleep 0.2
VODKA_RC="$(sed -n 's/^\[vodka exited with code \([0-9-]*\)\].*/\1/p' "$LARP_LINUX_LOG" | tail -n 1 | tr -d '\r')"

if [[ "$UMU_RC" -ne 0 ]]; then
  exit "$UMU_RC"
fi
if [[ -n "$VODKA_RC" && "$VODKA_RC" -ne 0 ]]; then
  exit "$VODKA_RC"
fi
