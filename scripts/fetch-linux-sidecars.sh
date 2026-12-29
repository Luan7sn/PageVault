#!/usr/bin/env bash
set -euo pipefail

LIBJXL_VERSION="${LIBJXL_VERSION:-v0.13.0}"
LIBAVIF_VERSION="${LIBAVIF_VERSION:-v1.4.2}"
TARGET_TRIPLE="${TARGET_TRIPLE:-x86_64-unknown-linux-gnu}"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
BIN_DIR="${REPO_ROOT}/src-tauri/binaries"

CJXL_DEST="${BIN_DIR}/cjxl-${TARGET_TRIPLE}"
AVIFENC_DEST="${BIN_DIR}/avifenc-${TARGET_TRIPLE}"

mkdir -p "${BIN_DIR}"

TMP_DIR="$(mktemp -d)"
cleanup() {
  rm -rf "${TMP_DIR}"
}
trap cleanup EXIT

verify_binary() {
  local bin="$1"
  if [[ ! -f "${bin}" ]] || [[ ! -x "${bin}" ]]; then
    return 1
  fi
  if ! "${bin}" --version >/dev/null 2>&1; then
    return 1
  fi
  if command -v ldd >/dev/null 2>&1; then
    local ldd_out
    ldd_out="$(ldd "${bin}" 2>&1 || true)"
    if echo "${ldd_out}" | grep -q "not found"; then
      return 1
    fi
  fi
  return 0
}

github_api_get() {
  local url="$1"
  if [[ -n "${GITHUB_TOKEN:-}" ]]; then
    curl -fsSL \
      -H "Accept: application/vnd.github+json" \
      -H "Authorization: Bearer ${GITHUB_TOKEN}" \
      "${url}"
  else
    curl -fsSL \
      -H "Accept: application/vnd.github+json" \
      "${url}"
  fi
}

unpack_archive() {
  local archive="$1"
  local dest="$2"
  mkdir -p "${dest}"

  case "${archive}" in
    *.tar.lz)
      tar --lzip -xf "${archive}" -C "${dest}"
      ;;
    *.tar.gz|*.tgz)
      tar -xzf "${archive}" -C "${dest}"
      ;;
    *.tar.xz)
      tar -xJf "${archive}" -C "${dest}"
      ;;
    *.zip)
      unzip -q -o "${archive}" -d "${dest}"
      local nested_tar
      nested_tar="$(find "${dest}" -maxdepth 2 -type f \( -name '*.tar.lz' -o -name '*.tar.gz' -o -name '*.tar.xz' \) | head -n 1 || true)"
      if [[ -n "${nested_tar}" ]]; then
        unpack_archive "${nested_tar}" "${dest}/nested"
      fi
      ;;
    *)
      echo "Unsupported archive format: ${archive}" >&2
      return 1
      ;;
  esac
}

find_jxl_asset_url() {
  local json="$1"
  echo "${json}" | jq -r '
    .assets[]
    | select(
        (.name | test("linux"; "i"))
        and (.name | test("x86_64|x64"; "i"))
        and (.name | test("static"; "i"))
      )
    | .browser_download_url
  ' | head -n 1
}

fetch_cjxl() {
  if verify_binary "${CJXL_DEST}"; then
    echo "Cache hit: ${CJXL_DEST}"
    "${CJXL_DEST}" --version
    return 0
  fi

  echo "Fetching static cjxl (${LIBJXL_VERSION}) for ${TARGET_TRIPLE}..."
  local release_json asset_url
  release_json="$(github_api_get "https://api.github.com/repos/libjxl/libjxl/releases/tags/${LIBJXL_VERSION}" || true)"
  asset_url="$(find_jxl_asset_url "${release_json:-{\}}")"

  if [[ -z "${asset_url}" ]] || [[ "${asset_url}" == "null" ]]; then
    echo "Tag ${LIBJXL_VERSION} did not expose a matching static Linux x86_64 asset; checking latest release..."
    release_json="$(github_api_get "https://api.github.com/repos/libjxl/libjxl/releases/latest")"
    asset_url="$(find_jxl_asset_url "${release_json}")"
  fi

  if [[ -z "${asset_url}" ]] || [[ "${asset_url}" == "null" ]]; then
    echo "Failed to locate static Linux x86_64 libjxl asset in GitHub Releases." >&2
    return 1
  fi

  local archive_name archive_path unpack_dir found_cjxl
  archive_name="$(basename "${asset_url}")"
  archive_path="${TMP_DIR}/${archive_name}"
  unpack_dir="${TMP_DIR}/cjxl-unpack"

  curl -fsSL -L -o "${archive_path}" "${asset_url}"
  unpack_archive "${archive_path}" "${unpack_dir}"

  found_cjxl="$(find "${unpack_dir}" -type f -name 'cjxl' | head -n 1 || true)"
  if [[ -z "${found_cjxl}" ]]; then
    echo "Could not find cjxl binary inside ${archive_name}." >&2
    return 1
  fi

  cp "${found_cjxl}" "${CJXL_DEST}"
  chmod +x "${CJXL_DEST}"

  if ! verify_binary "${CJXL_DEST}"; then
    echo "Downloaded cjxl failed verification." >&2
    return 1
  fi

  echo "Installed cjxl:"
  "${CJXL_DEST}" --version
}

build_avifenc_from_source() {
  echo "Building static avifenc (${LIBAVIF_VERSION}) from source..."
  local src_dir="${TMP_DIR}/libavif"
  git clone --depth 1 --branch "${LIBAVIF_VERSION}" https://github.com/AOMediaCodec/libavif.git "${src_dir}"

  cmake -S "${src_dir}" -B "${src_dir}/build" -G Ninja \
    -DCMAKE_BUILD_TYPE=Release \
    -DBUILD_SHARED_LIBS=OFF \
    -DAVIF_BUILD_APPS=ON \
    -DAVIF_CODEC_AOM=LOCAL \
    -DAVIF_LIBYUV=LOCAL \
    -DAVIF_ZLIBPNG=LOCAL \
    -DAVIF_JPEG=LOCAL

  cmake --build "${src_dir}/build" --target avifenc --parallel

  local built_bin="${src_dir}/build/avifenc"
  if [[ ! -f "${built_bin}" ]]; then
    built_bin="$(find "${src_dir}/build" -type f -name 'avifenc' | head -n 1 || true)"
  fi

  if [[ -z "${built_bin}" ]] || [[ ! -f "${built_bin}" ]]; then
    echo "Failed to locate built avifenc binary." >&2
    return 1
  fi

  cp "${built_bin}" "${AVIFENC_DEST}"
  chmod +x "${AVIFENC_DEST}"

  if ! verify_binary "${AVIFENC_DEST}"; then
    echo "Built avifenc failed verification." >&2
    return 1
  fi

  echo "Built and installed avifenc:"
  "${AVIFENC_DEST}" --version
}

fetch_or_build_avifenc() {
  if verify_binary "${AVIFENC_DEST}"; then
    echo "Cache hit: ${AVIFENC_DEST}"
    "${AVIFENC_DEST}" --version
    return 0
  fi

  local prebuilt_url="https://github.com/AOMediaCodec/libavif/releases/download/${LIBAVIF_VERSION}/linux-artifacts.zip"
  local zip_path="${TMP_DIR}/libavif-linux-artifacts.zip"
  local unpack_dir="${TMP_DIR}/avif-unpack"

  echo "Attempting to download prebuilt avifenc (${LIBAVIF_VERSION})..."
  if curl -fsSL -L -o "${zip_path}" "${prebuilt_url}"; then
    if unpack_archive "${zip_path}" "${unpack_dir}"; then
      local found_avifenc
      found_avifenc="$(find "${unpack_dir}" -type f -name 'avifenc' | head -n 1 || true)"
      if [[ -n "${found_avifenc}" ]]; then
        cp "${found_avifenc}" "${AVIFENC_DEST}"
        chmod +x "${AVIFENC_DEST}"
        if verify_binary "${AVIFENC_DEST}"; then
          echo "Installed prebuilt avifenc:"
          "${AVIFENC_DEST}" --version
          return 0
        fi
        echo "Prebuilt avifenc is not compatible with host runtime; falling back to static source build."
        rm -f "${AVIFENC_DEST}"
      fi
    fi
  else
    echo "Prebuilt libavif linux-artifacts.zip download failed; falling back to static source build."
  fi

  build_avifenc_from_source
}

fetch_cjxl
fetch_or_build_avifenc
