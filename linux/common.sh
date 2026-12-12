# Shared helpers for VODKA Linux/AMD build, setup, and launch scripts.
# Sourced by linux/build.sh, linux/setup.sh, and linux/run.sh.

vodka_repo_root() {
  local script_dir
  script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
  (cd "$script_dir/.." && pwd -P)
}

vodka_abspath() {
  local p="$1"
  if command -v realpath >/dev/null 2>&1; then
    realpath -m "$p"
  elif command -v readlink >/dev/null 2>&1; then
    readlink -f "$p" 2>/dev/null || printf '%s\n' "$p"
  else
    printf '%s\n' "$p"
  fi
}

vodka_is_inside_repo() {
  local candidate repo
  candidate="$(vodka_abspath "$1")"
  repo="$(vodka_abspath "$2")"
  [[ -f "$repo/.larp-root" ]] || return 1
  [[ "$candidate" == "$repo" || "$candidate" == "$repo/"* ]]
}

vodka_toolchain_channel() {
  local repo_root="$1"
  local file="$repo_root/rust-toolchain.toml"
  local channel=""
  if [[ -f "$file" ]]; then
    channel="$(sed -n 's/^[[:space:]]*channel[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$file" | head -n 1)"
  fi
  printf '%s\n' "${channel:-1.98.1}"
}

vodka_find_dxc() {
  if [[ -n "${DXC:-}" && -x "$DXC" ]]; then
    printf '%s\n' "$DXC"
    return 0
  fi
  if command -v dxc >/dev/null 2>&1; then
    command -v dxc
    return 0
  fi
  local cand
  while IFS= read -r cand; do
    if [[ -x "$cand" ]]; then
      printf '%s\n' "$cand"
      return 0
    fi
  done < <((compgen -G "$HOME/.local/share/dxc*/bin/dxc" 2>/dev/null || true) | sort -Vr)
  return 1
}

vodka_to_wine_path() {
  local abs
  abs="$(vodka_abspath "$1")"
  printf 'Z:%s\n' "${abs//\//\\}"
}

vodka_load_dirs() {
  local cfg="${VODKA_LINUX_CONFIG:-${XDG_CONFIG_HOME:-$HOME/.config}/vodka/linux.env}"
  local -a saved_names=()
  local -A saved_vals=()
  local var

  while IFS= read -r var; do
    [[ -n "$var" ]] || continue
    if [[ -n "${!var+x}" ]]; then
      saved_names+=("$var")
      saved_vals["$var"]="${!var}"
    fi
  done < <(compgen -e LARP_ || true; compgen -e VODKA_ || true; printf '%s\n' WINEPREFIX PROTONPATH GAMEID VKD3D_CONFIG VKD3D_FILTER_DEVICE_NAME RADV_EXPERIMENTAL AMD_VULKAN_ICD PROTON_FSR4_UPGRADE VK_DRIVER_FILES VK_ICD_FILENAMES)

  if [[ -f "$cfg" && "$cfg" != "/dev/null" ]]; then
    local allexport_was=0
    [[ $- == *a* ]] && allexport_was=1
    set -a
    # shellcheck source=/dev/null
    source "$cfg"
    if [[ "$allexport_was" -eq 0 ]]; then
      set +a
    fi
  fi

  for var in "${saved_names[@]}"; do
    export "$var=${saved_vals[$var]}"
  done

  if [[ -n "${LARP_HOME:-}" ]]; then
    LARP_LINUX_DATA="${LARP_LINUX_DATA:-$LARP_HOME}"
    LARP_LINUX_CACHE="${LARP_LINUX_CACHE:-$LARP_HOME/cache}"
  else
    LARP_LINUX_DATA="${LARP_LINUX_DATA:-${XDG_DATA_HOME:-$HOME/.local/share}/vodka}"
    LARP_LINUX_CACHE="${LARP_LINUX_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/vodka}"
  fi
}

vodka_load_config() {
  local repo_root="$1"
  vodka_load_dirs

  if vodka_is_inside_repo "$LARP_LINUX_DATA" "$repo_root"; then
    printf 'error: LARP_LINUX_DATA (%s) must be outside the vodka repo (%s) because of .larp-root.\n' "$LARP_LINUX_DATA" "$repo_root" >&2
    return 1
  fi
  if vodka_is_inside_repo "$LARP_LINUX_CACHE" "$repo_root"; then
    printf 'error: LARP_LINUX_CACHE (%s) must be outside the vodka repo (%s) because of .larp-root.\n' "$LARP_LINUX_CACHE" "$repo_root" >&2
    return 1
  fi

  if [[ -z "${WINEPREFIX:-}" ]]; then
    if [[ -f "$LARP_LINUX_DATA/pfx/pfx/system.reg" ]]; then
      WINEPREFIX="$LARP_LINUX_DATA/pfx"
    elif [[ -f "${XDG_DATA_HOME:-$HOME/.local/share}/larp/pfx/pfx/system.reg" ]]; then
      WINEPREFIX="${XDG_DATA_HOME:-$HOME/.local/share}/larp/pfx"
    else
      WINEPREFIX="$LARP_LINUX_DATA/pfx"
    fi
  fi
  export WINEPREFIX
  if vodka_is_inside_repo "$WINEPREFIX" "$repo_root"; then
    printf 'error: WINEPREFIX (%s) must be outside the vodka repo (%s) because of .larp-root.\n' "$WINEPREFIX" "$repo_root" >&2
    return 1
  fi

  export LARP_LINUX_DATA
  export LARP_LINUX_CACHE
  export LARP_LINUX_DLSS_DIR="${LARP_LINUX_DLSS_DIR:-$LARP_LINUX_DATA/dlss}"
  export LARP_LINUX_FSR_DIR="${LARP_LINUX_FSR_DIR:-$LARP_LINUX_DATA/fsr}"
  export LARP_LINUX_LOG="${LARP_LINUX_LOG:-$LARP_LINUX_DATA/play.log}"
}

vodka_proton_has_fsr4() {
  [[ -f "$1/proton" ]] &&
    grep -q 'PROTON_FSR4_UPGRADE' "$1/proton" 2>/dev/null &&
    grep -aq 'UpdateFfxApiProviderEx' "$1/files/lib/wine/x86_64-windows/amdxc64.dll" 2>/dev/null
}

vodka_proton_radv_skip() {
  local cand="$1"
  local name="${cand##*/}"
  local minor ver cachy_date

  if [[ "$name" =~ ^GE-Proton11-([0-9]+)(-|$) ]]; then
    minor="${BASH_REMATCH[1]}"
    if ((10#$minor < 16)); then
      return 0
    fi
  fi
  if [[ "$name" == proton-cachyos* ]] && [[ -f "$cand/version" ]]; then
    ver="$(<"$cand/version")"
    if [[ "$ver" =~ cachyos-11\.0-([0-9]{8})(-|$) ]]; then
      cachy_date="${BASH_REMATCH[1]}"
      if ((10#$cachy_date < 20261120)); then
        return 0
      fi
    fi
  fi
  return 1
}

vodka_ge_proton_fixed() {
  local name="${1##*/}"
  if [[ "$name" =~ ^GE-Proton([0-9]+)-([0-9]+)(-|$) ]]; then
    local major="${BASH_REMATCH[1]}" minor="${BASH_REMATCH[2]}"
    if ((10#$major > 11)) || { ((10#$major == 11)) && ((10#$minor >= 16)); }; then
      return 0
    fi
  fi
  return 1
}

vodka_find_fsr4_proton() {
  local root cand tier name
  local system="${LARP_SYSTEM_COMPAT_TOOLS:-/usr/share/steam/compatibilitytools.d}"
  while IFS=$'\t' read -r tier name cand; do
    if [[ "$name" =~ ^GE-Proton ]] && ! vodka_ge_proton_fixed "$name" \
      && [[ "$name" =~ ^GE-Proton11-([0-9]+)(-|$) ]]; then
      continue
    fi
    if vodka_proton_radv_skip "$cand"; then
      continue
    fi
    if vodka_proton_has_fsr4 "$cand"; then
      printf '%s\n' "$cand"
      return 0
    fi
  done < <(
    {
      for root in "$@"; do
        [[ -d "$root/compatibilitytools.d" ]] && compgen -G "$root/compatibilitytools.d/*" 2>/dev/null
      done
      [[ -d "$system" ]] && compgen -G "$system/*" 2>/dev/null
    } | while IFS= read -r cand; do
      name="${cand##*/}"
      if [[ "$name" == GE-Proton* ]] && vodka_ge_proton_fixed "$name"; then
        tier=2
      else
        tier=1
      fi
      printf '%s\t%s\t%s\n' "$tier" "$name" "$cand"
    done | sort -t$'\t' -k1,1nr -k2,2Vr
  )
  return 1
}

vodka_find_proton() {
  if [[ -n "${PROTONPATH:-}" ]]; then
    if [[ -f "$PROTONPATH/proton" ]]; then
      printf '%s\n' "$PROTONPATH"
      return 0
    fi
    return 1
  fi

  local steam_roots=(
    "$HOME/.local/share/Steam"
    "$HOME/.steam/root"
    "$HOME/.steam/steam"
    "$HOME/.var/app/com.valvesoftware.Steam/.local/share/Steam"
  )
  local system="${LARP_SYSTEM_COMPAT_TOOLS:-/usr/share/steam/compatibilitytools.d}"
  local gpu cand root
  gpu="$(vodka_detect_gpu)"

  if [[ "$gpu" == "amd" ]]; then
    cand="$(vodka_find_fsr4_proton "${steam_roots[@]}" || true)"
    if [[ -n "$cand" ]]; then
      printf '%s\n' "$cand"
      return 0
    fi
  fi

  for root in "${steam_roots[@]}"; do
    while IFS= read -r cand; do
      if [[ -f "$cand/proton" ]] && vodka_ge_proton_fixed "$cand"; then
        printf '%s\n' "$cand"
        return 0
      fi
    done < <((compgen -G "$root/compatibilitytools.d/GE-Proton*" 2>/dev/null || true) | sort -Vr)
  done

  for root in "${steam_roots[@]}"; do
    cand="$root/steamapps/common/Proton - Experimental"
    if [[ -f "$cand/proton" ]]; then
      printf '%s\n' "$cand"
      return 0
    fi
  done

  if [[ -d "$system" ]]; then
    while IFS= read -r cand; do
      if [[ -f "$cand/proton" ]] && ! vodka_proton_radv_skip "$cand"; then
        printf '%s\n' "$cand"
        return 0
      fi
    done < <((compgen -G "$system/proton-*" 2>/dev/null || true) | sort -Vr)
  fi
  return 1
}

vodka_detect_gpu() {
  local override="${LARP_LINUX_GPU:-auto}"
  override="${override,,}"
  case "$override" in
    nvidia|amd)
      printf '%s\n' "$override"
      return 0
      ;;
  esac

  local drm_dir="${LARP_DRM_SYSFS:-/sys/class/drm}"
  local vendor_file vendor has_nvidia=0 has_amd=0
  for vendor_file in "$drm_dir"/card*/device/vendor; do
    [[ -r "$vendor_file" ]] || continue
    vendor="$(<"$vendor_file")"
    vendor="${vendor,,}"
    case "$vendor" in
      0x10de) has_nvidia=1 ;;
      0x1002) has_amd=1 ;;
    esac
  done

  if [[ "$has_amd" -eq 1 && "$has_nvidia" -eq 0 ]]; then
    printf 'amd\n'
  elif [[ "$has_nvidia" -eq 1 ]]; then
    printf 'nvidia\n'
  elif [[ "$has_amd" -eq 1 ]]; then
    printf 'amd\n'
  else
    printf 'unknown\n'
  fi
}

# When multiple AMD GPUs are present (e.g. RX 9070 XT + Ryzen iGPU), return the
# discrete AMD GPU's name filter for VKD3D_FILTER_DEVICE_NAME.
vodka_detect_amd_device_filter() {
  if [[ -n "${VKD3D_FILTER_DEVICE_NAME:-}" ]]; then
    printf '%s\n' "$VKD3D_FILTER_DEVICE_NAME"
    return 0
  fi
  local drm_dir="${LARP_DRM_SYSFS:-/sys/class/drm}"
  local card count=0 best_vram=0 best_dev=""
  for card in "$drm_dir"/card[0-9]*; do
    [[ -r "$card/device/vendor" ]] || continue
    [[ "${card##*/}" == *-* ]] && continue
    local vendor
    vendor="$(<"$card/device/vendor")"
    [[ "${vendor,,}" == "0x1002" ]] || continue
    count=$((count + 1))
    local vram=0
    if [[ -r "$card/device/mem_info_vram_total" ]]; then
      vram="$(<"$card/device/mem_info_vram_total")"
    fi
    if (( vram > best_vram )); then
      best_vram="$vram"
      best_dev="$(<"$card/device/device")"
    fi
  done
  if (( count <= 1 )); then
    return 0
  fi
  # Ask vulkaninfo for the exact discrete GPU deviceName when available.
  if command -v vulkaninfo >/dev/null 2>&1; then
    local name
    name="$(vulkaninfo --summary 2>/dev/null | awk '
      /PHYSICAL_DEVICE_TYPE_DISCRETE_GPU/ { disc=1 }
      disc && /deviceName[[:space:]]*=/ {
        sub(/^.*deviceName[[:space:]]*=[[:space:]]*/, "")
        sub(/[[:space:]]*\(RADV.*$/, "")
        print
        exit
      }
    ')"
    if [[ -n "$name" ]]; then
      printf '%s\n' "$name"
      return 0
    fi
  fi
  case "${best_dev,,}" in
    0x7550) printf 'RX 9070 XT\n' ;;
    0x7551) printf 'RX 9070\n' ;;
    0x7552) printf 'RX 9070 GRE\n' ;;
    0x7590) printf 'RX 9060 XT\n' ;;
    0x7591) printf 'RX 9060\n' ;;
    0x744c) printf 'RX 7900\n' ;;
    0x7448) printf 'RX 7900 GRE\n' ;;
    0x747e) printf 'RX 7800 XT\n' ;;
    0x7470) printf 'RX 7700 XT\n' ;;
    0x7480) printf 'RX 7600\n' ;;
    0x73a5) printf 'RX 6950 XT\n' ;;
    0x73bf) printf 'RX 6800\n' ;;
    0x73df) printf 'RX 6700 XT\n' ;;
    0x73ff) printf 'RX 6600\n' ;;
    *) ;;
  esac
}

# Return 0 when an AMD RDNA 4 (GFX12 / RX 9000-series) discrete GPU is detected.
# RDNA 2 / RDNA 3 GPUs lack native FP8 FSR 4 hardware and should default to FSR 3.1
# unless the user explicitly sets PROTON_FSR4_UPGRADE=1.
vodka_is_rdna4() {
  local card vend dev
  for card in /sys/class/drm/card[0-9]*; do
    [[ -f "$card/device/vendor" && -f "$card/device/device" ]] || continue
    vend="$(<"$card/device/vendor")"
    [[ "${vend,,}" == "0x1002" ]] || continue
    dev="$(<"$card/device/device")"
    case "${dev,,}" in
      0x755*|0x756*|0x757*|0x758*|0x759*) return 0 ;;
    esac
  done
  if command -v vulkaninfo >/dev/null 2>&1; then
    if vulkaninfo --summary 2>/dev/null | grep -qiE 'GFX12|RX 90[67]0'; then
      return 0
    fi
  fi
  return 1
}

vodka_wine_system32_dir() {
  printf '%s/pfx/drive_c/windows/system32\n' "$WINEPREFIX"
}

vodka_has_native_d3dcompiler() {
  local dll size
  dll="$(vodka_wine_system32_dir)/d3dcompiler_47.dll"
  [[ -f "$dll" ]] || return 1
  size="$(stat -c '%s' "$dll" 2>/dev/null || wc -c < "$dll" 2>/dev/null || echo 0)"
  [[ "$size" -ge 1000000 ]]
}

vodka_has_old_d3dcompiler() {
  local dll
  dll="$(vodka_wine_system32_dir)/d3dcompiler_47.dll"
  [[ -f "$dll" ]] && [[ "$(sha256sum "$dll" | cut -d ' ' -f 1)" == "e994847e01a6f1e4cbdc5a864616ac262f67ee4f14db194984661a8d927ab7f4" ]]
}

# Check whether user.reg reports Windows 11 for vodka.exe (needed for AMD FSR FG).
vodka_has_win11_appdefault() {
  local reg="$1" exe="${2:-vodka.exe}"
  [[ -f "$reg" ]] || return 1
  awk -v target="$exe" '
    /^\[/ {
      low = tolower($0)
      inside = (index(low, "software\\\\wine\\\\appdefaults\\\\" tolower(target) "]") > 0)
      next
    }
    inside && tolower($0) ~ /^"version"="win11"/ { found = 1 }
    END { exit found ? 0 : 1 }
  ' "$reg"
}

vodka_collect_pv_paths() {
  local -a raw_paths=()
  local item existing target parent

  if [[ -n "${PRESSURE_VESSEL_FILESYSTEMS_RW:-}" ]]; then
    IFS=':' read -r -a existing <<< "$PRESSURE_VESSEL_FILESYSTEMS_RW"
    raw_paths+=("${existing[@]}")
  fi

  for item in "$@"; do
    [[ -n "$item" ]] || continue
    if [[ -e "$item" ]]; then
      if [[ -L "$item" ]]; then
        target="$(realpath -e "$item" 2>/dev/null || true)"
        if [[ -n "$target" ]]; then
          parent="$target"
          [[ -f "$parent" ]] && parent="$(dirname "$parent")"
          raw_paths+=("$parent")
        fi
      fi
      parent="$(vodka_abspath "$item")"
      [[ -f "$parent" ]] && parent="$(dirname "$parent")"
      raw_paths+=("$parent")
    else
      raw_paths+=("$(vodka_abspath "$item")")
    fi
  done

  local -A seen=()
  local -a filtered=()
  local p
  for p in "${raw_paths[@]}"; do
    [[ -n "$p" && "$p" != *:* ]] || continue
    case "$p" in
      /|/home|/home/*|/tmp|/tmp/*|/usr|/usr/*|/var|/var/*|/etc|/etc/*|/run|/run/*|/dev|/dev/*|/proc|/proc/*|/sys|/sys/*|/nix|/nix/*)
        continue
        ;;
    esac
    if [[ -z "${seen[$p]:-}" ]]; then
      seen["$p"]=1
      filtered+=("$p")
    fi
  done

  local IFS=':'
  printf '%s\n' "${filtered[*]:-}"
}

VODKA_IDLE_HOLDER_PID=""
vodka_inhibit_idle_start() {
  local val="${LARP_LINUX_INHIBIT_IDLE:-1}"
  [[ "${val,,}" == "0" || "${val,,}" == "off" ]] && return 0
  local desktop=":${XDG_CURRENT_DESKTOP:-}:"
  desktop="${desktop^^}"
  local tool=""
  local -a inhibitor=()
  case "$desktop" in
    *:GNOME:*)
      tool="gnome-session-inhibit"
      inhibitor=(gnome-session-inhibit --inhibit idle --reason "VODKA is running")
      ;;
    *:KDE:*)
      tool="kde-inhibit"
      inhibitor=(kde-inhibit --power --screenSaver)
      ;;
  esac
  if [[ -n "$tool" ]] && command -v "$tool" >/dev/null 2>&1; then
    "${inhibitor[@]}" bash -c 'while kill -0 "$1" 2>/dev/null; do sleep 1; done' _ "$$" >/dev/null 2>&1 &
    VODKA_IDLE_HOLDER_PID=$!
  fi
}

vodka_inhibit_idle_stop() {
  if [[ -n "$VODKA_IDLE_HOLDER_PID" ]]; then
    kill "$VODKA_IDLE_HOLDER_PID" 2>/dev/null || true
    VODKA_IDLE_HOLDER_PID=""
  fi
}
