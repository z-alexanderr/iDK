# Android client (Termux, arm64)

A second client for the same protocol, built for `aarch64-linux-android` and run inside
[Termux](https://termux.dev). The Linux client is untouched by this: `imessage`, `bin/imessage-client`,
the release tarball and `setup.sh` are exactly what they were.

## Status: builds, not yet run on a device

**Verified here:** the full dependency graph — including Apple's CoreADI emulation through
libunicorn, OpenSSL, ring and the Rust client — cross-compiles and links against NDK r27c as a
`aarch64` Android 24 PIE executable.

**Not verified here:** actually running it on Android hardware. I built this without a device or
emulator attached, so login, provisioning and messaging on Android are untested. Treat the first
run as an experiment and expect to fix something. If you hit a failure, `imessage doctor` output
plus the exact message is what I need to move it forward.

## Build (on an x86_64 Linux host)

```sh
rustup target add aarch64-linux-android
ANDROID_NDK=~/ndk/android-ndk-r27c ./android/build.sh
```

You need an Android NDK (r27c is what I used), `cmake`, and `libclang` for bindgen
(`LIBCLANG_PATH` if it is not in a usual place). The script produces
`android/dist/imessage-cli-android-arm64.tar.gz`.

Three Android-specific fixes live in `build.sh`, all forced by the NDK rather than by this project:

* `unicorn-engine-sys` links `-lpthread`, which bionic folds into libc; an empty archive satisfies it.
* Android's clang calls `__clear_cache` (ring's assembly reaches it) but the NDK ships no libgcc
  defining it, so a three-line C shim provides it.
* `cmake-rs` forwards `CMAKE_TOOLCHAIN_FILE` but not `ANDROID_ABI`, so the ABI is pinned in a wrapper
  toolchain file.

## Install (inside Termux)

The prebuilt tarball is attached to the [v0.5.1 release](https://github.com/z-alexanderr/iDK/releases/tag/v0.5.1-no-mac-preview) as `imessage-cli-android-arm64.tar.gz`, or produce it yourself with `android/build.sh`.

```sh
pkg install python clang curl p7zip
tar -xzf imessage-cli-android-arm64.tar.gz
cd imessage-cli-android-arm64
./imessage setup
./imessage login
```

Two differences from the Linux client:

* There is no bundled `wheels/` directory, because no aarch64-Android unicorn wheel exists. Setup
  compiles `unicorn==2.1.4` from source, which is why `pkg install clang` is required.
* Options are stored under Termux's home, so they survive as long as Termux does.

Everything else — the device identity, the 275 MB CoreADI download from Apple's iTunes 12.8.3, the
SHA-256 check, `imessage doctor`, `login`, `handles`, `send`, `receive`, `logout` — is the same
code as the Linux client, with only the paths and the platform gate changed.

## Why Termux rather than an APK

iMessage here is a long-lived push connection plus Apple's private provisioning protocol. An APK
would need a foreground service, notification plumbing and a JNI bridge to the same Rust code;
Termux reaches a working client with none of that. An APK is the sensible next step once the CLI
version is proven on real hardware.

## Not supported

* `armeabi-v7a`, `x86_64` Android.
* Running outside Termux: the launcher refuses to start, because Python and 7z must be the Android
  builds.
