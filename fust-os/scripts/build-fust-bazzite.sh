#!/usr/bin/env bash
#
# Compile the Fust compiler and Fust OS .ft programs, stage fust-bin for
# Containerfile, and optionally build the Bazzite container image or bootc ISO.
#
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
FUST_OS_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
REPO_ROOT="$(cd "${FUST_OS_DIR}/.." && pwd)"

BUILD_BIN_DIR="${FUST_OS_DIR}/build/fust-bin"
STAGE_BIN_DIR="${FUST_OS_DIR}/fust-bin"
FUST_SRC_DIR="${FUST_OS_DIR}/fust-src"

IMAGE_TAG="${IMAGE_TAG:-localhost/fust-bazzite:latest}"
ISO_OUTPUT_DIR="${FUST_OS_DIR}/build/iso"

MODE="compile-only"

usage() {
    cat <<EOF
Usage: $(basename "$0") [OPTIONS]

Options:
  --compile-only   Compile target/release/fust and all 10 .ft binaries,
                   then stage fust-bin/ for Containerfile (default)
  --build          Compile/stage binaries and run podman build
  --iso            Compile/stage, run podman build, and generate bootc ISO
  -h, --help       Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --compile-only)
            MODE="compile-only"
            shift
            ;;
        --build|--podman)
            MODE="build"
            shift
            ;;
        --iso|--bootc)
            MODE="iso"
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "error: unknown option '$1'" >&2
            usage >&2
            exit 1
            ;;
    esac
done

echo "==> Building Fust compiler (release)..."
cargo build --release --manifest-path "${REPO_ROOT}/Cargo.toml" -p fust-cli
FUST_COMPILER="${REPO_ROOT}/target/release/fust"

if [[ ! -x "${FUST_COMPILER}" ]]; then
    echo "error: expected compiler binary at ${FUST_COMPILER}" >&2
    exit 1
fi

echo "==> Preparing ${BUILD_BIN_DIR}..."
rm -rf "${BUILD_BIN_DIR}"
mkdir -p "${BUILD_BIN_DIR}"
cp "${FUST_COMPILER}" "${BUILD_BIN_DIR}/fust"
chmod +x "${BUILD_BIN_DIR}/fust"

# Map each .ft source file to its installed binary name.
declare -A FT_TARGETS=(
    ["fust-wm.ft"]="fust-wm"
    ["fust-shell.ft"]="fust-shell"
    ["fust-launch.ft"]="fust-launch"
    ["fust-settings.ft"]="fust-settings"
    ["fust-oobe.ft"]="fust-oobe"
    ["fust-update.ft"]="fust-update"
    ["fust-ujust-picker.ft"]="ujust-picker"
    ["fust-edit.ft"]="fust-edit"
    ["fust-just.ft"]="fust-just"
    ["fust-cli-tools.ft"]="fust-cli"
)

echo "==> Compiling 10 Fust OS binaries..."
for src_name in "${!FT_TARGETS[@]}"; do
    out_name="${FT_TARGETS[${src_name}]}"
    src_path="${FUST_SRC_DIR}/${src_name}"
    out_path="${BUILD_BIN_DIR}/${out_name}"
    if [[ ! -f "${src_path}" ]]; then
        echo "error: missing Fust source file ${src_path}" >&2
        exit 1
    fi
    echo "  -> ${src_name} -> ${out_name}"
    "${FUST_COMPILER}" build "${src_path}" -O -o "${out_path}"
    chmod +x "${out_path}"
done

echo "==> Staging fust-bin into ${STAGE_BIN_DIR}..."
rm -rf "${STAGE_BIN_DIR}"
mkdir -p "${STAGE_BIN_DIR}"
cp -a "${BUILD_BIN_DIR}/." "${STAGE_BIN_DIR}/"

if [[ "${MODE}" == "compile-only" ]]; then
    echo "==> Compile-only complete. Staged binaries in ${STAGE_BIN_DIR}:"
    ls -lh "${STAGE_BIN_DIR}"
    exit 0
fi

echo "==> Running podman build (${IMAGE_TAG})..."
podman build \
    -f "${FUST_OS_DIR}/Containerfile" \
    -t "${IMAGE_TAG}" \
    "${FUST_OS_DIR}"

if [[ "${MODE}" == "iso" ]]; then
    echo "==> Generating bootc ISO in ${ISO_OUTPUT_DIR}..."
    mkdir -p "${ISO_OUTPUT_DIR}"
    podman run \
        --rm \
        -it \
        --privileged \
        --pull=newer \
        --security-opt label=type:unconfined_t \
        -v "${ISO_OUTPUT_DIR}:/output" \
        -v /var/lib/containers/storage:/var/lib/containers/storage \
        quay.io/centos-bootc/bootc-image-builder:latest \
        --type iso \
        "${IMAGE_TAG}"
fi
