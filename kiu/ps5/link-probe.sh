#!/usr/bin/env bash
set -euo pipefail
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
template=${PS5_REXGLUE_TEMPLATE:-$HOME/PS5_ReXGlueTemplate}
vulkan=${PS5_VULKAN_DIR:-$HOME/PS5_Vulkan}
sdk=${PS5_PAYLOAD_SDK:-$template/.deps/native/ps5-payload-sdk}
build=${ZAKURO_PS5_BUILD_DIR:-$root/target/ps5-bringup}
archive=${ZAKURO_PS5_ARCHIVE:-$root/target/ps5-posix-std/x86_64-unknown-freebsd/iter/libzakuro_core.a}
mkdir -p "$build/template/tools" "$build/title/sce_sys"
test -f "$archive" || { printf 'Build the Rust static archive first: %s\n' "$archive" >&2; exit 2; }
cp "$template/tools/link-title.sh" "$template/tools/check-module-layout.py" "$build/template/tools/"
# The copied ReXGlue recipe links the probe in an isolated staging directory.
# Its component manifest is for ReXGlue games, so stop before staging it.
sed -i '/^python3 .*stage-notices\.py/d' "$build/template/tools/link-title.sh"
# Discard unused FreeBSD standard-library sections before resolving PS5 imports.
printf '{ local: pthread_setname_np; dl_iterate_phdr; };\n' > "$build/probe-local.map"
sed -i 's/--eh-frame-hdr /--eh-frame-hdr --gc-sections --version-script "$work\/probe-local.map" /' \
    "$build/template/tools/link-title.sh"
cp "$root/kiu/ps5/param.json" "$build/title/sce_sys/"
# the icon made by kiu/ps5/title-art.py, or the plain one kept with the source
if [[ -f "$root/kiu/ps5/icon0.png" ]]; then
    cp "$root/kiu/ps5/icon0.png" "$build/title/sce_sys/icon0.png"
else
    cp "$root/kiu/ps5/icon0-placeholder.png" "$build/title/sce_sys/icon0.png"
fi
# the home-screen backdrop (kiu/ps5/title-art.py), when it has been made
for art in pic0.dds pic1.dds; do
    [[ -f "$root/kiu/ps5/$art" ]] && cp "$root/kiu/ps5/$art" "$build/title/sce_sys/"
done
PS5_PAYLOAD_SDK="$sdk" sh "$vulkan/tooling/prospero-clang18" -std=c11 -O2 -fPIC \
    -I "$vulkan/.deps/native/radv-release/include" -c "$root/kiu/ps5/entry.c" -o "$build/entry.o"
objects=("$build/entry.o" "$archive")
if [[ -n ${ZAKURO_PS5_GAME_ARCHIVE:-} ]]; then
    test -f "$ZAKURO_PS5_GAME_ARCHIVE" || { printf 'Missing game archive: %s\n' "$ZAKURO_PS5_GAME_ARCHIVE" >&2; exit 2; }
    objects+=("$ZAKURO_PS5_GAME_ARCHIVE")
fi
bash "$build/template/tools/link-title.sh" "$build" "$vulkan" "$sdk" "$build/title" "${objects[@]}"
