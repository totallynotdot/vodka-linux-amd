#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
# shellcheck source=/dev/null
source "$SCRIPT_DIR/common.sh"

REPO_ROOT="$(vodka_repo_root)"
TOOLCHAIN_DEFAULT="$(vodka_toolchain_channel "$REPO_ROOT")"

PROFILE="release"
FEATURES=()
CHECK_DEPS=0
CARGO_ARGS=()

usage() {
  cat <<'EOF'
Usage: linux/build.sh [options] [-- cargo-args...]

Cross-compile vodka.exe (x86_64-pc-windows-msvc) and replacement shaders on Linux.

Options:
  --diag         Build with profile 'diag' and '--features diagnostics'
  --tracy        Build with profile 'tracy' and '--features tracy'
  --check-deps   Verify required build tools and Rust target, then exit
  -h, --help     Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --diag) PROFILE="diag"; FEATURES+=(diagnostics); shift ;;
    --tracy) PROFILE="tracy"; FEATURES+=(tracy); shift ;;
    --check-deps) CHECK_DEPS=1; shift ;;
    -h|--help) usage; exit 0 ;;
    --) shift; CARGO_ARGS+=("$@"); break ;;
    *) CARGO_ARGS+=("$1"); shift ;;
  esac
done

missing_tools=()
for cmd in cargo-xwin clang-cl lld-link; do
  if ! command -v "$cmd" >/dev/null 2>&1; then
    missing_tools+=("$cmd")
  fi
done

DXC_BIN="$(vodka_find_dxc || true)"
if [[ -z "$DXC_BIN" ]]; then
  missing_tools+=(dxc)
fi

if [[ "${#missing_tools[@]}" -gt 0 ]]; then
  printf 'error: missing required build tool(s): %s\n' "${missing_tools[*]}" >&2
  printf '  Arch/CachyOS: pacman -S clang lld llvm cargo-xwin directx-shader-compiler\n' >&2
  exit 1
fi

export DXC="$DXC_BIN"
export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-$TOOLCHAIN_DEFAULT}"
export TARGET_CPU="${TARGET_CPU:-znver3}"
export RUSTFLAGS="${RUSTFLAGS:--C target-cpu=$TARGET_CPU}"

if ! rustup target list --installed --toolchain "$RUSTUP_TOOLCHAIN" 2>/dev/null | grep -qx 'x86_64-pc-windows-msvc'; then
  printf 'error: Rust %s target x86_64-pc-windows-msvc is not installed.\n' "$RUSTUP_TOOLCHAIN" >&2
  printf 'Run: rustup target add --toolchain %s x86_64-pc-windows-msvc\n' "$RUSTUP_TOOLCHAIN" >&2
  exit 1
fi

if [[ "$CHECK_DEPS" -eq 1 ]]; then
  printf 'OK: cargo-xwin, clang-cl, lld-link, dxc (%s), and Rust %s (x86_64-pc-windows-msvc) are ready.\n' "$DXC" "$RUSTUP_TOOLCHAIN"
  exit 0
fi

build_cmd=(
  cargo xwin build
  --profile "$PROFILE"
  -p larp
  --target x86_64-pc-windows-msvc
  --xwin-arch x86_64
)
if [[ "${#FEATURES[@]}" -gt 0 ]]; then
  feature_csv="$(IFS=,; printf '%s' "${FEATURES[*]}")"
  build_cmd+=(--features "$feature_csv")
fi
build_cmd+=("${CARGO_ARGS[@]}")

cd "$REPO_ROOT"
"${build_cmd[@]}"

exe_path="$REPO_ROOT/target/x86_64-pc-windows-msvc/$PROFILE/vodka.exe"
dxil_count="$(find "$REPO_ROOT/target/shader-replace" -maxdepth 1 -type f -name '*.dxil' 2>/dev/null | wc -l)"

if [[ ! -f "$exe_path" ]]; then
  printf 'error: build finished but %s was not produced.\n' "$exe_path" >&2
  exit 1
fi

printf 'Built: %s (%s compiled replacement shaders in target/shader-replace)\n' "$exe_path" "$dxil_count"
