<div align="center">

<img src="assets/hero.png" alt="iDK — iMessage on Linux, no Mac required" width="1254">

**I built a way to use iMessage from Linux without owning a Mac.**

![Status](https://img.shields.io/badge/status-experimental-orange?style=flat-square&labelColor=0d0d0f)
![Linux x86_64](https://img.shields.io/badge/platform-x86__64%20Linux-1f6feb?style=flat-square&labelColor=0d0d0f)
[![License](https://img.shields.io/badge/license-MIT%20%2B%20copyleft%20vendored-3fb950?style=flat-square&labelColor=0d0d0f)](LICENSE)
[![GitHub releases](https://img.shields.io/github/v/release/z-alexanderr/iDK?include_prereleases&style=flat-square&color=1f6feb&labelColor=0d0d0f)](https://github.com/z-alexanderr/iDK/releases)

[**Get started**](#get-started) · [**The commands**](#the-commands) · [**What happens to my data?**](#what-happens-to-my-data) · [**Build from source**](#build-from-source)

</div>

---

## Why I built it

Every guide for iMessage on Linux starts the same way: own a Mac, sign in, and export its hardware identity. I didn’t want to own a Mac to read my messages. So `imessage` generates its own device identity, provisions itself against Apple’s services, and signs in with your Apple Account — all on the Linux machine in front of you.

```text
● ● ●                                      imessage / default
───────────────────────────────────────────────────────────
I D K
NO MAC · NO EXPORT · NO RELAY

$ ./imessage doctor
$ ./imessage setup
$ ./imessage connect
$ ./imessage login
$ ./imessage handles
$ ./imessage send --from you@example.com friend@example.com "hello from linux"
```

There is no Mac in that transcript, no exported `.plist`, and no relay server. The identity is generated locally and stays on your machine. Re-running `setup` keeps the same identity, including for profiles created by the earlier export-based release.

## Get started

One command installs the pinned release and runs setup:

```sh
curl -fsSL https://raw.githubusercontent.com/z-alexanderr/iDK/main/setup.sh | bash
```

That downloads the ~37 MB release, checks it against a SHA-256 pinned in the script, unpacks into `~/.local/share/idk`, and runs `imessage setup`. It preflights your system first — Linux, x86_64, Python 3.10+, `venv`, `curl`, `tar`, `7z` — and stops before downloading anything if something's missing.

**Setup does not sign in.** It generates your device identity and provisions local authentication, then stops. Run `imessage login` yourself afterwards, in your own terminal, so your password and 2FA code never touch a script.

```sh
cd ~/.local/share/idk
./imessage login
./imessage handles
```

You’ll need **x86_64 Linux with glibc 2.39+** (Ubuntu 24.04 baseline), **Python 3.10+** with `venv`, and the libraries below. Windows users can run an x86_64 Linux distribution under WSL2.

**ARM64 is not supported.** This isn’t just a packaging gap: the activation path runs Apple’s x86-64 CoreADI framework inside Unicorn with only the x86 backend compiled in, and one dependency needs x86-64 assembly that has no ARM equivalent here. Porting it means reworking that layer and re-verifying activation, not swapping a build target. On an ARM machine, run an x86_64 VM.

```sh
sudo apt update
sudo apt install python3 python3-venv libatomic1 libgcc-s1 zlib1g curl p7zip-full ca-certificates
```

The script checks every one of those up front and names what's missing, so a bare container image or minimal cloud VM fails in the first second instead of halfway through setup. `libatomic1` and `python3-venv` are the two that minimal Ubuntu images most often omit.

<details>
<summary>Options: a different directory, profile, or version</summary>

```sh
IDK_DIR=~/apps/idk curl -fsSL https://raw.githubusercontent.com/z-alexanderr/iDK/main/setup.sh | bash
IDK_PROFILE=work curl -fsSL https://raw.githubusercontent.com/z-alexanderr/iDK/main/setup.sh | bash
IDK_VERSION=v0.5.1-no-mac-preview curl -fsSL https://raw.githubusercontent.com/z-alexanderr/iDK/main/setup.sh | bash
```

`IDK_VERSION` accepts any release tag, but only the pinned tag is checksum-verified; anything else prints a warning. `IDK_PROFILE` sets up a second, fully separate identity and account.

</details>

<details>
<summary>Options: installing by hand instead</summary>

The script is short and readable — [read it first](setup.sh) if you prefer. The manual equivalent:

```sh
gh release download v0.5.1-no-mac-preview -R z-alexanderr/iDK \
  -p "imessage-cli-linux-x86_64-v0.5.1-no-mac-preview.tar.gz" -D ~/Downloads
cd ~/Downloads && sha256sum imessage-cli-linux-x86_64-v0.5.1-no-mac-preview.tar.gz
# expect fd2fa31f876ed8be6432826cb507c6173e5b9730f6ec641684b69e4e821cc683
mkdir -p ~/idk && tar -xzf imessage-cli-linux-x86_64-v0.5.1-no-mac-preview.tar.gz -C ~/idk
cd ~/idk && ./imessage setup
```

The tarball contains a top-level directory, so `--strip-components=1` is what the script uses to unpack flat.

</details>
<details>
<summary>What setup downloads, and why</summary>

`doctor` reports what’s missing before you start, and exits nonzero on a fresh install — that’s expected. `setup` then:

1. generates a unique software device identity and computes its encoded validation fields,
2. installs the bundled Unicorn wheel into a private per-profile virtual environment, with no PyPI access,
3. downloads the roughly 275 MB Apple iTunes 12.8.3 installer, verifies its pinned SHA-256, and extracts the CoreADI emulator asset locally.

So first setup needs internet access, `curl`, `7z`, and a system CA certificate store. Apple’s asset is never redistributed in the release. Interrupted setup can be resumed by running it again, and a profile with leftover authentication state but a missing identity is rejected rather than silently being given a different one.

</details>

## How I use it

**To send**, I address the message from one of my registered handles, and attach files if I want:

```sh
./imessage send --from you@example.com friend@example.com "Hello from Linux"
./imessage send --file ./photo.jpg friend@example.com "A photo"
```

**To receive**, I leave one terminal listening and pipe the events where I want them:

```sh
./imessage receive
./imessage receive > inbox.jsonl
```

**To check myself** without guessing, I use commands that don’t touch my account:

```sh
./imessage handles      # which addresses this account can send from
./imessage doctor       # are the components installed and healthy
```

I kept logout honest. It unregisters the device with Apple first, waits for the removal to show up, and only then clears local credentials. If the remote half fails it deletes nothing and exits nonzero, so a retry is safe.

## The commands

| When I want to… | I run… |
| :--- | :--- |
| Check what’s missing | `./imessage doctor` |
| Generate an identity and provision locally | `./imessage setup` |
| Prepare offline, without downloading anything | `./imessage setup --offline` |
| Connect to Apple push | `./imessage connect` |
| Sign in to my Apple Account | `./imessage login` |
| List my sending addresses | `./imessage handles` |
| Send text or files | `./imessage send --from ME TO "TEXT"` · `--file PATH` |
| Listen for incoming messages | `./imessage receive` |
| Unregister the device and clear credentials | `./imessage logout` |
| Use a second account | `./imessage --profile work login` |
| See the version | `./imessage --version` |

I put the global flags (`--profile`, `--version`) before the command. `--profile` selects a whole separate identity and account, so the same install can hold more than one Apple Account without them touching.

## Signing out

```sh
./imessage logout
```

This is the command I fixed last. Earlier versions could report success without Apple actually dropping the registration, because Apple’s device directory doesn’t list the current device. Now the request is always sent, then corroborated.

One thing it deliberately can’t do: an entry under **Settings → [your name] → Devices** is an *Apple Account trusted device*, not an iMessage registration. Removing that is Apple’s call, made from another signed-in device.

## What happens to my data?

<details>
<summary><strong>My identity: generated, never copied</strong></summary>

`setup` creates a device-specific identity from the OS random source — serial, board serial, UUIDs, ROM and network address are unique to your profile. It reads no host hardware identifiers and ships no pre-generated device identity. The state lives under `${XDG_STATE_HOME:-$HOME/.local/state}/imessage-cli/PROFILE`, with 0700 directories and 0600 files.

</details>

<details>
<summary><strong>My password: used, not stored</strong></summary>

`login` asks for your Apple Account email, a hidden password, and a hidden verification code when Apple requires one. The password isn’t saved, and the whole thing runs in your interactive terminal — I never run it for you. If you explicitly set `IMESSAGE_CREDENTIALS_FILE`, it reads email and password from the first two lines of that private file, which must not be group- or world-readable. No credential-file location is searched for automatically.

</details>

<details>
<summary><strong>My tokens: on disk, not encrypted</strong></summary>

Session tokens are protected by file permissions only — there’s no keyring integration. On a shared machine, treat your profile directory as the secret it is.

</details>

<details>
<summary><strong>My messages: what a “success” send means</strong></summary>

A send returns when Apple acknowledges the message for a recipient device. That is **not** a read receipt, and it is **not** proof of delivery. If a send times out, delivery is unknown — do not auto-resend, because the recipient may already have the message. Acknowledgement from only your own synced device doesn’t count as recipient acceptance.

</details>

<details>
<summary><strong>Apple: the part I can’t sugarcoat</strong></summary>

This is an unofficial client. It emulates Apple’s private services, which Apple’s terms do not permit, and accounts using such clients have been locked. Use an account you can afford to lose — a spare is the sane choice. `login`, `send` and `logout` touch your real account; `doctor` does not.

</details>

## Build from source

These are the checks I run from a local checkout:

```sh
python3 tools/build.py                 # stripped binary → bin/imessage-client
python3 tools/build.py --test          # CLI unit tests
python3 tools/build.py --activation-tests
python3 tools/build.py --logout-tests
python3 tools/test-portable.py         # offline launcher suite
```

You’ll need Rust/Cargo, a C/C++ toolchain, CMake, Clang/libclang, Protobuf/protoc, Perl and pkg-config. Set `LIBCLANG_PATH` if libclang is outside the system library path and `BINDGEN_EXTRA_CLANG_ARGS` if the system C headers aren’t found automatically; the vendored `unicorn-engine-sys` build script shells out to `cmake`, so point `IMESSAGE_BUILD_ENV` at a Python environment that has it when `cmake` isn’t on `PATH`. A first build needs network access for the locked Cargo registry dependencies.

The workspace root is `vendor/rustpush`, not the repository root. `tools/build.py` handles that for you.

## Android (Termux, arm64)

There is a second client target for `aarch64-linux-android`, built to run inside Termux. The Linux
files above are unchanged by it — same launcher, same binary, same installer.

**It builds; it has not been run on a phone yet.** The whole dependency graph, including the
CoreADI emulation through libunicorn, cross-compiles and links against NDK r27c. Login and messaging
on Android are unverified because I had no device to test on.

```sh
ANDROID_NDK=~/ndk/android-ndk-r27c ./android/build.sh
```

See [`android/README.md`](android/README.md) for the Termux install steps, the three NDK workarounds
the build needs, and what is deliberately out of scope.

<details>
<summary><strong>Release history</strong></summary>

| Version | Change |
| :--- | :--- |
| **v0.5.1** | Logout always sends the deregistration request, then corroborates it |
| v0.5 | Remote device unregistration on logout |
| v0.4 | Recipient-aware send completion; local logout |
| v0.3 | Mac software signer for activation |

See [`VERIFICATION.md`](VERIFICATION.md) for exactly which stages were tested, and which still need live-account confirmation.

</details>

## License

The original work here — the `imessage` launcher, the native client in `src/`, my patches and the tooling in `tools/` — is **MIT** licensed. See [`LICENSE`](LICENSE).

The vendored trees under `vendor/` keep their upstream licenses and are **not** relicensed: `nac-lab` (AGPL-3.0-only), `macadi` (GPL-2.0-only), `apple-private-apis` (MPL-2.0) and `macos-activation-signer` (LGPL-2.1-or-later). All four are compiled into the shipped binary, so redistributing it carries their copyleft obligations. Dependency licenses are in [`DEPENDENCIES.json`](DEPENDENCIES.json); provenance and attribution are in [`NOTICE.md`](NOTICE.md).

If something breaks, [open an issue](https://github.com/z-alexanderr/iDK/issues) with the command you ran and what happened. Please leave out passwords, verification codes, and anything from your profile directory.

---

<div align="center">

**My main account:** [@z-alexanderr](https://github.com/z-alexanderr)

<sub>Not affiliated with Apple Inc.</sub>

</div>
