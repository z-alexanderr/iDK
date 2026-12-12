#!/usr/bin/env bash
# Build the Android (Termux, aarch64) client from these sources.
#
# Host requirements: x86_64 Linux, an Android NDK, cmake, and rustup with the
# aarch64-linux-android target installed. Nothing here touches the Linux build.
#
#   ANDROID_NDK=~/ndk/android-ndk-r27c ./android/build.sh
#
# Result: android/dist/imessage-cli-android-arm64.tar.gz
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
root=$(dirname "$here")
ndk=${ANDROID_NDK:-${HOME}/ndk/android-ndk-r27c}
toolchain="$ndk/toolchains/llvm/prebuilt/linux-x86_64"
api=${ANDROID_API:-24}
abi=arm64-v8a

die() { printf 'build: %s\n' "$*" >&2; exit 1; }
[ -d "$toolchain" ] || die "set ANDROID_NDK to an NDK tree (looked in $ndk)"
for tool in cargo cmake; do
  command -v "$tool" >/dev/null 2>&1 || die "$tool is not on PATH"
done
compiler="$toolchain/bin/aarch64-linux-android$api-clang"
[ -x "$compiler" ] || die "no $compiler in $ndk"

# libclang drives bindgen for unicorn's headers. Prefer an explicit override.
if [ -z "${LIBCLANG_PATH:-}" ]; then
  for candidate in "$toolchain/lib" /usr/lib/llvm-*/lib /usr/lib; do
    if compgen -G "$candidate/libclang.so*" >/dev/null; then LIBCLANG_PATH=$candidate; break; fi
  done
fi
[ -n "${LIBCLANG_PATH:-}" ] || die "set LIBCLANG_PATH to a directory containing libclang.so"

# Android's clang emits __clear_cache, but the NDK ships no libgcc that defines
# it. Provide it once here rather than patching the unicorn crate.
stubs=$(mktemp -d)
trap 'rm -rf "$stubs"' EXIT
cat > "$stubs/clear_cache.c" <<'EOF'
/* The NDK has no libgcc, so __clear_cache is defined here for ring's asm. */
void __clear_cache(void *begin, void *end) {
    __builtin___clear_cache((char *)begin, (char *)end);
}
EOF
"$compiler" -c -O2 -o "$stubs/clear_cache.o" "$stubs/clear_cache.c"

# unicorn-engine-sys asks the linker for -lpthread, which bionic folds into
# libc. An empty archive satisfies the request without changing the code.
"$toolchain/bin/llvm-ar" rcs "$stubs/libpthread.a"

# cmake-rs forwards CMAKE_TOOLCHAIN_FILE but not ANDROID_ABI, so the ABI is
# pinned inside a wrapper toolchain file.
cat > "$stubs/arm64.cmake" <<'EOF'
set(ANDROID_ABI arm64-v8a)
set(ANDROID_PLATFORM android-24)
include($ENV{ANDROID_NDK}/build/cmake/android.toolchain.cmake)
EOF

export ANDROID_NDK="$ndk"
export CMAKE_TOOLCHAIN_FILE="$stubs/arm64.cmake"
export LIBCLANG_PATH
export CC_aarch64_linux_android="$compiler"
export AR_aarch64_linux_android="$toolchain/bin/llvm-ar"
export RANLIB_aarch64_linux_android="$toolchain/bin/llvm-ranlib"
export BINDGEN_EXTRA_CLANG_ARGS="--target=aarch64-linux-android$api -resource-dir $toolchain/lib/clang/18 -isystem $toolchain/lib/clang/18/include -isystem $toolchain/sysroot/usr/include -isystem $toolchain/sysroot/usr/include/aarch64-linux-android"
# Rust's aarch64-linux-android target spec names the host "cc" as its linker and
# cargo does not consult CC_<target> for that, so point it at the NDK driver.
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$compiler"
export RUSTFLAGS="-L $stubs -C link-arg=$stubs/clear_cache.o"

cd "$root/vendor/rustpush"
cargo build --locked --release --target aarch64-linux-android \
  --bin imessage-portable --features remote-anisette-v3

binary=target/aarch64-linux-android/release/imessage-portable
"$toolchain/bin/llvm-strip" "$binary"

# Assemble the same layout the Linux release uses, minus the bundled wheels:
# on Android the launcher builds its own unicorn from source.
stage="$here/dist/imessage-cli-android-arm64"
rm -rf "$stage"
mkdir -p "$stage/bin"
cp "$binary" "$stage/bin/imessage-client"
cp "$here/imessage" "$stage/imessage"
chmod 755 "$stage/imessage" "$stage/bin/imessage-client"
cp -r "$root/tools" "$stage/tools"
tar -czf "$here/dist/imessage-cli-android-arm64.tar.gz" -C "$here/dist" imessage-cli-android-arm64
rm -rf "$stage"

printf 'built %s\n' "$here/dist/imessage-cli-android-arm64.tar.gz"
