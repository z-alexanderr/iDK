# Portable iMessage CLI — no-Mac preview

**v0.5.1 preview:** adds remote device unregistration to logout. v0.5.1 always sends Apple the deregistration request; v0.5 could skip it when Apple's device directory omitted the current device. No-Mac setup, provisioning, validation, activation and push reconnection passed on Linux; recipient-aware send completion and local logout were verified in v0.4. A user also reported successful spare-account login and messaging in the test VM. See `VERIFICATION.md` for agent-run checks and remaining limits.

An experimental, standalone **x86_64 Linux** build of the direct iMessage CLI. Unpack the release anywhere and run `./imessage`. No Rust compiler, Docker, Mac relay, or third-party anisette server is needed to use it. Windows users can use an x86_64 Linux distribution under WSL2; native Windows, macOS, and ARM Linux executables are not included.

**No Mac or hardware export is required by setup.** `./imessage setup` generates a unique software device identity locally, computes its encoded validation fields, and provisions the local authentication emulator. Sign-in uses your own Apple Account and verification code. The identity is saved and reused; it is never copied from the build machine or another user's account.

This is an experimental generated-identity path. Local setup, Apple machine provisioning, account authentication, and iMessage registration are distinct stages. See `VERIFICATION.md` for which stages were actually tested; a successful setup alone is not proof that Apple will accept every account for iMessage.

This release contains the direct CLI, including sending attachments. The personal Jarvis bot, its tools, contacts, prompts, service configuration, and accounts are not part of this portable edition.

## Requirements

- x86_64 Linux with glibc 2.39 or newer (Ubuntu 24.04 baseline).
- Python 3.10 or newer with `venv` and pip support.
- `libatomic.so.1`, `libgcc_s.so.1`, and `libz.so.1`.
- For first setup: internet access, `curl`, `7z`, and a system CA certificate store. Setup downloads the roughly 275 MB Apple iTunes installer, verifies its pinned SHA-256, and extracts the CoreADI emulator asset locally. The Apple asset is not included in the release.

On Ubuntu 24.04:

```sh
sudo apt update
sudo apt install python3 python3-venv libatomic1 libgcc-s1 zlib1g curl p7zip-full ca-certificates
```

## First setup — entirely on Linux

From the extracted release:

```sh
./imessage doctor
./imessage setup
./imessage connect
./imessage login
./imessage handles
```

`doctor` reports missing components before setup; a nonzero exit is expected on a fresh installation. `setup` generates and saves a device identity, installs the bundled Unicorn wheel into a private per-profile virtual environment without PyPI access, downloads CoreADI, and provisions local authentication. Repeating setup preserves the same identity, including for profiles created by the earlier export-based release. Interrupted setup can be resumed by running it again. A profile with leftover authentication state but a missing device identity is rejected rather than silently assigned a different identity.

`login` asks for your Apple Account email, a hidden password, and a hidden verification code when required. The password is not saved. It attempts Apple Account authentication and messaging identity registration; those stages still need live-account verification for this preview. It does not send a message. Run it yourself in an interactive terminal. If you explicitly set `IMESSAGE_CREDENTIALS_FILE`, it reads email and password from the first two lines of that private file instead; group/other permissions must be disabled. No personal credential-file location is searched automatically.

## Messaging

```sh
./imessage handles
./imessage send --from you@example.com recipient@example.com "Hello"
./imessage send --file ./photo.jpg recipient@example.com "A photo"
./imessage receive
```

The `--from` address must be one of your registered handles. If omitted, the first handle is used. Phone numbers accept international `+countrycode` format; unprefixed ten-digit numbers are interpreted as US/Canada numbers. Quote message text and paths containing spaces. Attachments are limited to five files, each up to 20 MiB.

`receive` displays incoming events as JSON until Ctrl-C. Run one command at a time for a given profile; stop `receive` before sending. Send returns when Apple accepts the message for a recipient device, without waiting for every additional device to finish retrying. An acknowledgement for only your own synced devices does not count as recipient success. A push acknowledgement is not a delivery/read receipt. If a send times out, delivery is unknown; do not automatically resend.

Other diagnostic commands: `validate`, `connect`, `auth-check`, and `login-probe EMAIL`. `validate`, `connect`, and `login-probe` contact Apple; `doctor` is offline. `auth-check` exercises the already-provisioned local authentication-header generator without activating push or signing into an account. `validate` and `connect` do not prove account registration or delivery. `setup --offline` generates the identity and installs the bundled Python dependency but skips Apple asset download and provisioning.

## Separate accounts and moving the release

Use a named profile consistently for each additional account/device:

```sh
./imessage --profile second setup
./imessage --profile second login
./imessage --profile second handles
```

State defaults to `${XDG_STATE_HOME:-$HOME/.local/state}/imessage-cli/PROFILE`. `IMESSAGE_STATE_DIR` explicitly selects an alternative location and cannot be combined with a nondefault `--profile`. Profile directories use mode 0700, and newly written account files use 0600. Tokens and software private keys are protected by filesystem permissions; they are not encrypted at rest by this preview.

You can move or replace the release directory without moving your account state. To move between computers, copy only the clean release and set up a fresh profile. Do not distribute a configured profile or its Python environment. To sign out of the selected profile, run `imessage logout` or `imessage --logout`. For a named profile use `imessage --profile NAME logout`. Logout first unregisters that profile's iMessage device with Apple and confirms the device is absent from the account's registration list, then clears saved account credentials, push credentials, messaging keys and recipient cache while retaining device identity, machine provisioning and downloaded setup assets. It refuses while another command holds the profile lock. If the remote step fails, times out or cannot be confirmed, it deletes nothing, keeps the credentials needed to retry, and exits nonzero. Run `imessage login` to sign in again. It does not change Apple Account trusted-device status or delete an explicitly configured external credentials file. In particular, an entry under Settings → [your name] → Devices is an Apple Account trusted device, not an iMessage registration; logout cannot remove it. Remove that entry from another signed-in Apple device if you no longer want it.

Generated identities are private local state, not shared fixtures. The archive includes no configured device identity, user hardware export, account tokens, login credentials, provisioned ADI identity, message history, or Apple runtime binary. Source, pinned dependency versions, and upstream license notices accompany it.

## Optional compatibility import

If you already have a hardware export, `./imessage setup /path/to/hardware.b64` still supports it. This is optional. An existing profile is never switched to different hardware implicitly. For an older export without `os_version`, pass `--macos-version VERSION`. The legacy exporter remains in `tools/export-hardware.py` for users who choose this route; it is not part of the normal setup flow.

## Rebuilding and verification

The `vendor` directory snapshots the modified dependency sources used for this build. Cargo registry dependencies remain pinned in `vendor/rustpush/Cargo.lock`. Install Rust/Cargo, a C/C++ toolchain, CMake, Clang/libclang, Protobuf/protoc, Perl, and pkg-config, then run:

```sh
python3 tools/materialize-macos-signer.py
python3 tools/build.py
python3 tools/build.py --test
python3 tools/build.py --activation-tests
python3 tools/test-portable.py
```

Set `LIBCLANG_PATH` if libclang is outside the system library search path, and `BINDGEN_EXTRA_CLANG_ARGS` if the system C headers are not found automatically. The vendored `unicorn-engine-sys` build script shells out to `cmake`; if it is not on `PATH`, point `IMESSAGE_BUILD_ENV` at a Python environment that has it. A first build needs network access for the locked Cargo registry dependencies. The build is independent of the release tarball: this tree rebuilds against the vendored sources and the crates in `wheels/` are only needed for runtime setup, which downloads the Apple CoreADI asset itself — nothing private is committed, so a rebuild produces a functionally identical binary rather than a byte-identical one. `tools/build.py` writes the stripped native executable to `bin/imessage-client`. The build does not provision an account or use an existing installation's state.

Activation signing uses generic Mac software constants and OpenSSL, without reading hardware or invoking an Apple runtime. The materialization command reproduces the bundled signer assets from pinned source. Native signature tests cover all ten signing identities.

The test suite uses generated/synthetic identities and temporary profiles. It verifies independent identity generation, persistence, encoded validation fields, private files, compatibility imports, profile locking, relocation to a path with spaces, and offline emulator installation/import. Container verification uses `tools/test.Dockerfile` with the release mounted read-only and the test container's network disabled. See `VERIFICATION.md` for the actual results and remaining live-account checks.

Modern `pair-tetra`/PQ3 support is not added by this packaging work. This remains an unofficial experimental client, not an Apple-supported application.


## License

The original work in this repository — the `imessage` launcher, the native client in `src/`, the maintainer's patches and the tooling in `tools/` — is MIT licensed; see `LICENSE`.

The vendored trees under `vendor/` keep their upstream licenses and are **not** relicensed by that grant. Several are copyleft and are compiled into the shipped binary: `vendor/nac-lab` (AGPL-3.0-only), `vendor/macadi` (GPL-2.0-only), `vendor/rustpush/third_party/apple-private-apis` (MPL-2.0) and `vendor/macos-activation-signer` (LGPL-2.1-or-later). Registry dependencies and their licenses are in `DEPENDENCIES.json`; provenance and attribution are in `NOTICE.md`.

Redistributing the binary therefore carries those copyleft obligations. Publishing this repository under MIT does not remove them.