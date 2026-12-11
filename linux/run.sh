#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
SCRIPT_PATH="$SCRIPT_DIR/$(basename "${BASH_SOURCE[0]}")"
# shellcheck source=/dev/null
source "$SCRIPT_DIR/common.sh"

REPO_ROOT="$(shadex_repo_root)"
shadex_load_config "$REPO_ROOT"

DRY_RUN=0
RUN_SETUP=0
NO_TAIL=0
PRINT_ENV=0
PROFILE="release"
GAME_ARG=""
PASS_ARGS=()

usage() {
  cat <<'EOF'
Usage: linux/run.sh [options] [game_exe_or_dir] [-- extra shadex args...]

Launch an Xbox Series title via shadex.exe inside Proton (umu-run).

Options:
  --dry-run                Prepare without passing --execute to shadex.exe
  --setup                  Run linux/setup.sh before launching
  --profile <name>         Binary profile: release (default), diag, or tracy
  --gpu <auto|nvidia|amd>  Override GPU vendor detection
  --no-tail                Do not stream play.log to stdout while running
  --print-env              Print resolved environment and command, then exit
  -h, --help               Show this help message
EOF
}

ORIG_ARGS=("$@")
while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run)
      DRY_RUN=1
      shift
      ;;
    --setup)
      RUN_SETUP=1
      shift
      ;;
    --profile)
      if [[ $# -lt 2 ]]; then
        printf 'error: --profile requires an argument.\n' >&2
        exit 1
      fi
      PROFILE="$2"
      shift 2
      ;;
    --gpu)
      if [[ $# -lt 2 ]]; then
        printf 'error: --gpu requires auto, nvidia, or amd.\n' >&2
        exit 1
      fi
      export SHADEX_LINUX_GPU="$2"
      shift 2
      ;;
    --no-tail)
      NO_TAIL=1
      shift
      ;;
    --print-env)
      PRINT_ENV=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    --)
      shift
      PASS_ARGS+=("$@")
      break
      ;;
    -*)
      PASS_ARGS+=("$1")
      shift
      ;;
    *)
      if [[ -z "$GAME_ARG" ]]; then
        GAME_ARG="$1"
      else
        PASS_ARGS+=("$1")
      fi
      shift
      ;;
  esac
done

case "$PROFILE" in
  release|diag|tracy) ;;
  *)
    printf 'error: invalid profile "%s" (expected release, diag, or tracy).\n' "$PROFILE" >&2
    exit 1
    ;;
esac

if [[ "$RUN_SETUP" -eq 1 && "$PRINT_ENV" -eq 0 ]]; then
  "$SCRIPT_DIR/setup.sh"
fi

if [[ "$PRINT_ENV" -eq 0 ]] && ! command -v umu-run >/dev/null 2>&1; then
  shadex_reexec_in_nix "$REPO_ROOT" "$SCRIPT_PATH" "${ORIG_ARGS[@]}" || true
  printf 'error: umu-run is required to launch shadex under Proton.\n' >&2
  if [[ -f "$REPO_ROOT/flake.nix" ]]; then
    printf 'Install umu-launcher or run: nix develop "%s"\n' "$REPO_ROOT" >&2
  else
    printf 'Install umu-launcher.\n' >&2
  fi
  exit 1
fi

GAME_INPUT="${GAME_ARG:-${SHADEX_GAME_EXE:-}}"
if [[ -z "$GAME_INPUT" ]]; then
  printf 'error: no game executable specified.\n' >&2
  printf 'Pass /path/to/game_scarlett_master.exe or set SHADEX_GAME_EXE in ~/.config/shadex/linux.env.\n' >&2
  exit 1
fi

if [[ -d "$GAME_INPUT" ]]; then
  if [[ -f "$GAME_INPUT/game_scarlett_master.exe" ]]; then
    GAME_EXE="$GAME_INPUT/game_scarlett_master.exe"
  elif [[ -f "$GAME_INPUT/game/game_scarlett_master.exe" ]]; then
    GAME_EXE="$GAME_INPUT/game/game_scarlett_master.exe"
  else
    printf 'error: could not find game_scarlett_master.exe inside directory "%s".\n' "$GAME_INPUT" >&2
    exit 1
  fi
else
  GAME_EXE="$GAME_INPUT"
fi

if [[ ! -f "$GAME_EXE" ]]; then
  printf 'error: game executable not found: %s\n' "$GAME_EXE" >&2
  exit 1
fi
GAME_EXE="$(shadex_abspath "$GAME_EXE")"
GAME_DIR="$(dirname "$GAME_EXE")"

SHADEX_EXE="$REPO_ROOT/target/x86_64-pc-windows-msvc/$PROFILE/shadex.exe"
if [[ ! -f "$SHADEX_EXE" && -f "$REPO_ROOT/bin/shadex.exe" ]]; then
  # Release package layout: prebuilt binary beside the linux/ folder.
  SHADEX_EXE="$REPO_ROOT/bin/shadex.exe"
fi
if [[ ! -f "$SHADEX_EXE" ]]; then
  printf 'error: shadex.exe not found at %s\n' "$SHADEX_EXE" >&2
  printf 'Build it first with: %s/build.sh%s, or use a release package (bin/shadex.exe).\n' "$SCRIPT_DIR" "$([[ "$PROFILE" == "release" ]] || printf ' --%s' "$PROFILE")" >&2
  exit 1
fi

PROTON_DIR="$(shadex_find_proton || true)"
if [[ -z "$PROTON_DIR" ]]; then
  printf 'error: no Steam Proton installation found. Set PROTONPATH=/path/to/proton.\n' >&2
  exit 1
fi

if [[ ! -f "$WINEPREFIX/pfx/system.reg" ]]; then
  printf 'warning: Proton prefix %s is not initialized yet; run %s/setup.sh first for best results.\n' "$WINEPREFIX" "$SCRIPT_DIR" >&2
elif shadex_has_old_d3dcompiler; then
  printf 'warning: d3dcompiler_47.dll is an outdated 2013 version; run %s/setup.sh to update it for host ray tracing.\n' "$SCRIPT_DIR" >&2
elif ! shadex_has_native_d3dcompiler; then
  printf 'warning: native d3dcompiler_47.dll is not installed in %s/pfx; host ray tracing will stay disabled until %s/setup.sh runs.\n' "$WINEPREFIX" "$SCRIPT_DIR" >&2
fi

if [[ -n "${SHADEX_RESOLUTION:-}" ]]; then
  printf 'warning: SHADEX_RESOLUTION=%s is set; Xbox Series X builds allocate a fixed 64 MiB 4K backbuffer arena and can assert on lower resolutions.\n' "$SHADEX_RESOLUTION" >&2
fi

GPU_VENDOR="$(shadex_detect_gpu)"
CPUS="$(nproc 2>/dev/null || echo 8)"
PRELOAD_DEFAULT="$(( (CPUS * 3) / 4 ))"
[[ "$PRELOAD_DEFAULT" -lt 4 ]] && PRELOAD_DEFAULT=4
[[ "$PRELOAD_DEFAULT" -gt 18 ]] && PRELOAD_DEFAULT=18

DSTORAGE_DEFAULT="$(( (CPUS * 2) / 3 ))"
[[ "$DSTORAGE_DEFAULT" -lt 4 ]] && DSTORAGE_DEFAULT=4
[[ "$DSTORAGE_DEFAULT" -gt 16 ]] && DSTORAGE_DEFAULT=16

export GAMEID="${GAMEID:-umu-default}"
export PROTONPATH="$PROTON_DIR"
# When SHADEX_PIPELINE_BLOBS=0 (#732 RADV/RDNA2 workaround), avoid forcing
# vkd3d-proton's pipeline_library_app_cache unless the user set VKD3D_CONFIG.
_blobs_lower="${SHADEX_PIPELINE_BLOBS:-1}"
_blobs_lower="${_blobs_lower,,}"
if [[ "$_blobs_lower" != "0" && "$_blobs_lower" != "off" ]]; then
  export VKD3D_CONFIG="${VKD3D_CONFIG:-pipeline_library_app_cache}"
fi

export SHADEX_CACHE_DIR="${SHADEX_CACHE_DIR:-$(shadex_to_wine_path "$SHADEX_LINUX_CACHE")}"
export SHADEX_DATA_DIR="${SHADEX_DATA_DIR:-$(shadex_to_wine_path "$SHADEX_LINUX_DATA/data")}"

SHADER_REPLACE_DIR="$REPO_ROOT/target/shader-replace"
if [[ ! -d "$SHADER_REPLACE_DIR" && -d "$REPO_ROOT/bin/shader-replace" ]]; then
  # Release package layout.
  SHADER_REPLACE_DIR="$REPO_ROOT/bin/shader-replace"
fi
if [[ -d "$SHADER_REPLACE_DIR" && -z "${SHADEX_SHADER_REPLACE:-}" ]]; then
  export SHADEX_SHADER_REPLACE
  SHADEX_SHADER_REPLACE="$(shadex_to_wine_path "$SHADER_REPLACE_DIR")"
fi

export SHADEX_FRAME_RATE="${SHADEX_FRAME_RATE:-60}"
# Leave SHADEX_PRELOAD_THREADS unset unless the user chose one so shadex's
# RAM- and UMA-aware worker cap protects 16 GB systems and handhelds (#456, #755).
export SHADEX_DSTORAGE_WORKERS="${SHADEX_DSTORAGE_WORKERS:-$DSTORAGE_DEFAULT}"
export SHADEX_DSTORAGE_STAGING_MB="${SHADEX_DSTORAGE_STAGING_MB:-128}"
export SHADEX_DSTORAGE_CACHE_GB="${SHADEX_DSTORAGE_CACHE_GB:-64}"

dlss_symlinks=()
case "$GPU_VENDOR" in
  nvidia)
    export PROTON_FORCE_NVAPI="${PROTON_FORCE_NVAPI:-1}"
    export VKD3D_FILTER_DEVICE_NAME="${VKD3D_FILTER_DEVICE_NAME:-NVIDIA}"
    export DXVK_FILTER_DEVICE_NAME="${DXVK_FILTER_DEVICE_NAME:-NVIDIA}"
    export __GL_SHADER_DISK_CACHE="${__GL_SHADER_DISK_CACHE:-1}"
    export __GL_SHADER_DISK_CACHE_SKIP_CLEANUP="${__GL_SHADER_DISK_CACHE_SKIP_CLEANUP:-1}"
    export __GL_SHADER_DISK_CACHE_PATH="${__GL_SHADER_DISK_CACHE_PATH:-$SHADEX_LINUX_CACHE/gl-shader-cache}"

    if [[ -e "$SHADEX_LINUX_DLSS_DIR/nvngx_dlss.dll" ]]; then
      export SHADEX_DLSS_PATH="${SHADEX_DLSS_PATH:-$(shadex_to_wine_path "$SHADEX_LINUX_DLSS_DIR")}"
      export SHADEX_UPSCALER="${SHADEX_UPSCALER:-dlss}"
      export SHADEX_UPSCALER_SCALE="${SHADEX_UPSCALER_SCALE:-balanced}"
      export SHADEX_REFLEX="${SHADEX_REFLEX:-boost}"
      dlss_symlinks+=("$SHADEX_LINUX_DLSS_DIR/nvngx_dlss.dll")
      if [[ -e "$SHADEX_LINUX_DLSS_DIR/nvngx_dlssg.dll" ]]; then
        export SHADEX_FRAME_GENERATION="${SHADEX_FRAME_GENERATION:-2x}"
        export SHADEX_FRAME_GENERATOR="${SHADEX_FRAME_GENERATOR:-dlss}"
        dlss_symlinks+=("$SHADEX_LINUX_DLSS_DIR/nvngx_dlssg.dll")
      fi
      if [[ -e "$SHADEX_LINUX_DLSS_DIR/nvngx_dlssd.dll" ]]; then
        dlss_symlinks+=("$SHADEX_LINUX_DLSS_DIR/nvngx_dlssd.dll")
      fi
    fi
    ;;
  amd)
    export AMD_VULKAN_ICD="${AMD_VULKAN_ICD:-RADV}"
    # The glass prepass is left out for AMD's Windows compiler (amdxc64), which
    # RADV is not: keep it.
    export SHADEX_AMD_GLASS_PREPASS="${SHADEX_AMD_GLASS_PREPASS:-1}"
    # FSR 4 in place of FSR 3.1, when this Proton can (shadex_proton_has_fsr4).
    if shadex_proton_has_fsr4 "$PROTON_DIR"; then
      export PROTON_FSR4_UPGRADE="${PROTON_FSR4_UPGRADE:-1}"
    fi
    if [[ -z "${SHADEX_FSR_PATH:-}" && -f "$SHADEX_LINUX_FSR_DIR/amd_fidelityfx_loader_dx12.dll" ]]; then
      SHADEX_FSR_PATH="$(shadex_to_wine_path "$SHADEX_LINUX_FSR_DIR")"
      export SHADEX_FSR_PATH
    elif [[ -z "${SHADEX_FSR_PATH:-}" && -f "$REPO_ROOT/bin/fsr/amd_fidelityfx_loader_dx12.dll" ]]; then
      # Release package: the DLLs it ships.
      SHADEX_FSR_PATH="$(shadex_to_wine_path "$REPO_ROOT/bin/fsr")"
      export SHADEX_FSR_PATH
    fi
    if [[ "${SHADEX_RADV_TRANSFER_QUEUE:-0}" == "1" ]]; then
      case ",${RADV_EXPERIMENTAL:-}," in
        *,transfer_queue,*) ;;
        ,,) export RADV_EXPERIMENTAL="transfer_queue" ;;
        *) export RADV_EXPERIMENTAL="${RADV_EXPERIMENTAL},transfer_queue" ;;
      esac
    fi
    if [[ -n "${SHADEX_FSR_PATH:-}" ]]; then
      export SHADEX_UPSCALER="${SHADEX_UPSCALER:-fsr}"
      export SHADEX_UPSCALER_SCALE="${SHADEX_UPSCALER_SCALE:-balanced}"
    fi
    ;;
esac

PV_RW="$(shadex_collect_pv_paths \
  "$REPO_ROOT" \
  "$GAME_DIR" \
  "$SHADEX_LINUX_DATA" \
  "$SHADEX_LINUX_CACHE" \
  "$WINEPREFIX" \
  "$SHADEX_LINUX_DLSS_DIR" \
  "${dlss_symlinks[@]}")"
if [[ -n "$PV_RW" ]]; then
  export PRESSURE_VESSEL_FILESYSTEMS_RW="$PV_RW"
fi

SHADEX_EXE_WIN="$(shadex_to_wine_path "$SHADEX_EXE")"
GAME_EXE_WIN="$(shadex_to_wine_path "$GAME_EXE")"
LOG_WIN="$(shadex_to_wine_path "$SHADEX_LINUX_LOG")"

RUN_ARGS=("run" "$GAME_EXE_WIN")
if [[ "$DRY_RUN" -eq 0 ]]; then
  RUN_ARGS+=("--execute")
fi
RUN_ARGS+=("${PASS_ARGS[@]}")

if [[ "$PRINT_ENV" -eq 1 ]]; then
  cat <<EOF
GPU vendor:                   $GPU_VENDOR
PROTONPATH:                   $PROTONPATH
WINEPREFIX:                   $WINEPREFIX
SHADEX_LINUX_DATA:              $SHADEX_LINUX_DATA
SHADEX_LINUX_CACHE:             $SHADEX_LINUX_CACHE
PRESSURE_VESSEL_FILESYSTEMS_RW=${PRESSURE_VESSEL_FILESYSTEMS_RW:-}
SHADEX_CACHE_DIR:               $SHADEX_CACHE_DIR
SHADEX_DATA_DIR:                $SHADEX_DATA_DIR
SHADEX_SHADER_REPLACE:          ${SHADEX_SHADER_REPLACE:-}
SHADEX_DLSS_PATH:               ${SHADEX_DLSS_PATH:-}
SHADEX_UPSCALER:                ${SHADEX_UPSCALER:-}
SHADEX_UPSCALER_SCALE:          ${SHADEX_UPSCALER_SCALE:-}
SHADEX_FRAME_GENERATION:        ${SHADEX_FRAME_GENERATION:-}
SHADEX_FRAME_GENERATOR:         ${SHADEX_FRAME_GENERATOR:-}
SHADEX_REFLEX:                  ${SHADEX_REFLEX:-}
SHADEX_DISPLAY_MODE:            ${SHADEX_DISPLAY_MODE:-}
SHADEX_PRELOAD_THREADS:         ${SHADEX_PRELOAD_THREADS:-}
SHADEX_DSTORAGE_WORKERS:        ${SHADEX_DSTORAGE_WORKERS:-}
SHADEX_EXE_WIN:                 $SHADEX_EXE_WIN
GAME_EXE_WIN:                 $GAME_EXE_WIN
LOG_WIN:                      $LOG_WIN
EOF
  exit 0
fi

mkdir -p "$(dirname "$SHADEX_LINUX_LOG")" "$SHADEX_LINUX_DATA/data" "$SHADEX_LINUX_CACHE/gl-shader-cache"
: > "$SHADEX_LINUX_LOG"

BATCH_ARGS=()
for arg in "${RUN_ARGS[@]}"; do
  # Quote any argument that contains spaces for cmd.exe.
  if [[ "$arg" == *[[:space:]]* ]]; then
    BATCH_ARGS+=("\"$arg\"")
  else
    BATCH_ARGS+=("$arg")
  fi
done

BATCH_FILE="$(mktemp -p "$SHADEX_LINUX_CACHE" shadex-launch.XXXXXX.cmd)"
BATCH_WIN="$(shadex_to_wine_path "$BATCH_FILE")"

cat > "$BATCH_FILE" <<EOF
@echo off
"$SHADEX_EXE_WIN" ${BATCH_ARGS[*]} > "$LOG_WIN" 2>&1
set SHADEX_RC=%ERRORLEVEL%
echo [shadex exited with code %SHADEX_RC%] >> "$LOG_WIN"
exit /b %SHADEX_RC%
EOF

TAIL_PID=""
cleanup() {
  shadex_inhibit_idle_stop
  if [[ -n "$TAIL_PID" ]]; then
    kill "$TAIL_PID" 2>/dev/null || true
    wait "$TAIL_PID" 2>/dev/null || true
  fi
  rm -f "$BATCH_FILE"
}
trap cleanup EXIT

if [[ "$NO_TAIL" -eq 0 ]]; then
  tail -n +1 -f "$SHADEX_LINUX_LOG" &
  TAIL_PID=$!
fi

if [[ "$DRY_RUN" -eq 0 ]]; then
  shadex_inhibit_idle_start || true
fi

# AMD's FidelityFX frame generation reads the Windows build and does not start on a Windows 10
# build, which is what a Proton prefix reports ("the context could not be made (FidelityFX 6)").
# Report Windows 11 to shadex.exe only (Wine's per-program setting), once per prefix.
# SHADEX_WIN11=0 leaves the prefix as it is.
if [[ "$DRY_RUN" -eq 0 && "$GPU_VENDOR" == "amd" && -n "${SHADEX_FSR_PATH:-}" && "${SHADEX_WIN11:-1}" != "0" ]]     && ! shadex_has_win11_appdefault "$WINEPREFIX/pfx/user.reg"; then
  printf 'Reporting Windows 11 to shadex.exe for FSR frame generation (SHADEX_WIN11=0 skips this)...
'
  if ! umu-run reg add 'HKCU\Software\Wine\AppDefaults\shadex.exe' /v Version /t REG_SZ /d win11 /f >/dev/null 2>&1; then
    printf 'warning: could not set Windows 11 for shadex.exe: FSR frame generation may not start.
' >&2
  fi
fi

set +e
umu-run cmd /c "$BATCH_WIN"
UMU_RC=$?
set -e

sleep 0.2
SHADEX_RC="$(sed -n 's/^\[shadex exited with code \([0-9-]*\)\].*/\1/p' "$SHADEX_LINUX_LOG" | tail -n 1 | tr -d '\r')"

# A run that ended before its first frame (#4000): say what is known and which
# Proton to try, whatever the exit status was.
shadex_no_first_frame_hint "$SHADEX_LINUX_LOG" "$PROTON_DIR"

if [[ "$UMU_RC" -ne 0 ]]; then
  exit "$UMU_RC"
fi
if [[ -n "$SHADEX_RC" && "$SHADEX_RC" -ne 0 ]]; then
  exit "$SHADEX_RC"
fi
