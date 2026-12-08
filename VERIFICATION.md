# Verification — December 6, 2026

## v0.5.1 — logout always sends the deregistration

The v0.5 pre-check treated absence from `id-get-dependent-registrations` as "already unregistered". That directory lists the account's other devices and does not reliably include this one, so the check could return success without sending anything, while the CLI still printed a verified-absent message. A real logout reproduced it: the command reported success, deleted the local credentials and left the device registered.

`unregister_device` now always sends the empty-services request, and a failed pre-read can no longer block it. A status-0 IDS response is required. When the directory did list the device beforehand, the CLI still waits for it to disappear and fails closed otherwise; when it did not, the CLI reports that Apple accepted the request but removal could not be corroborated, instead of claiming verification.

- **13 Rust CLI unit tests, 5 activation tests, 3 logout protocol tests and 22 offline launcher tests pass.**
- Live unregistration remains unverified. The failed v0.5 run deleted the only saved credentials, so a retest needs a fresh login on a disposable account.
- Scope: this removes the IDS/iMessage registration only. An entry under Settings → [your name] → Devices is an Apple Account trusted device; the client stores no GSA session state and has no code path to remove one. A user who checked that list after logout found the device still there.

## v0.5 remote device unregistration

`imessage logout` and `imessage --logout` now unregister the selected profile's iMessage device before deleting any local credential. The native client sends Apple's register-with-empty-services request (the upstream `deregister_self` approach, imessage-cleanup revision `4f9cdfdf`) signed with that profile's own push and auth keys, then re-reads `id-get-dependent-registrations` for up to about twelve seconds to confirm its own push token is gone. A device that is already absent returns success without inventing state.

Any network error, nonzero IDS status, unparsable response or unconfirmed removal exits nonzero and leaves `account.plist`, `push.plist`, `keystore.plist` and `id-cache.plist` untouched, so the same command can be retried. The launcher holds the profile lock and the native child does not inherit it, so the remote call cannot deadlock on the lock; the native call is capped at 90 seconds and the launcher at 100. Symlinked credential state is rejected before the native client runs, so no linked file is read or unlinked.

- **13 Rust CLI unit tests passed**, unchanged from v0.4.
- **5 activation library tests passed**, unchanged.
- **3 new Rust logout protocol tests passed** (own-token matching, malformed directory rejection, top-level and nested status errors); 23 library tests total.
- **22 offline launcher tests passed**, including seven logout cases: credential cleanup with setup retention, repeatable fresh logout, active-lock refusal, account-symlink and push-symlink rejection without touching the target, remote-failure preservation with a successful retry, missing native executable, named-profile isolation and invalid-argument preflight.
- **Live remote logout was not verified.** No real account was logged out and the test VM remains signed in. The confirmation path was exercised only against mocked native responses.

## v0.4 send completion and logout

The CLI now finishes a send on acknowledgement for a requested recipient device and cancels remaining background retries. Acknowledgement from only a sender's synced device does not count as recipient acceptance. Timeout/rejection paths remain explicit about unknown delivery. The earlier live v0.3 diagnostic timed out waiting for the full retry task.

Both `imessage logout` and `imessage --logout` clear the selected profile's saved account/push credentials, key store and recipient cache, including interrupted-write temporary files. Device identity, machine provisioning and runtime assets are retained. Logout operates under the profile lock and does not revoke devices at Apple.

- **13 Rust CLI unit tests passed**, including four new send-completion cases using real broadcast channels and background tasks: prompt recipient acceptance/cancellation, self-sync-only timeout, rejection and missing acknowledgement.
- **19 offline integration tests passed**, including six new logout cases: credential cleanup/setup retention, repeatable fresh logout, active-lock refusal, symlink target safety, profile isolation and invalid-argument preflight.
- A user reported successful spare-account sign-in and messaging in the Ubuntu test VM. Account login was performed interactively by the user; credentials were not supplied to the agent.
- **Live v0.4 send-exit passed:** an explicitly authorized diagnostic message was acknowledged for a recipient device, printed acceptance, and exited with status 0 in **1.32 seconds**. No forced shutdown was needed. The user's real session is preserved; logout is tested on synthetic profiles.

## Earlier no-Mac activation verification

v0.3's fresh activation and reconnection fix is unchanged. Five activation library tests passed in that release, including native signature vectors for all ten software signing identities. All earlier no-Mac provisioning and credential-free checks below remain applicable.

## Causal activation check

Two requests used the same saved generated Linux profile, CSR, and exact serialized activation payload, SHA-256 `84650e5192a51e7fc6ac9e391c189bc0163a4e9f5d5b17b1b0c4500089e0d503`. Only the software signer and its certificate chain changed:

- Legacy pypush: HTTP 200, 5,039 bytes, `SIGNATURE_VERIFICATION_FAILED`, no certificate.
- Mac software signer: HTTP 200, 4,914 bytes, certificate issued and matching the original CSR's public key.

All ten upstream APN FairPlay public certificates match certificates embedded in this MacBook's signed apsd executable (macOS 27.2, build 26B5101f); all keys match their certificates. No account keychain or hardware identity was read. Pinned source and native vectors: [apple-crates APS](https://tangled.org/dadoum.zone/apple-crates/blob/main/aps/README.md), commit `b6e2ac2e5eb971fed221e298a043d6a61402645b`.

## Passed

- Optimized, stripped x86_64 Linux executable built with Rust 1.99.1 and locked Cargo dependencies. Existing upstream warnings remain; no rustfmt run.
- **v0.3 baseline: 27 tests passed:** 9 CLI unit tests, 13 offline integration tests, and 5 activation tests. The two new signer tests failed against the old signer before the fix, then passed. They check thirteen native signature vectors covering all ten identities and every key/certificate pair. The three parser tests cover multiline Protocol XML, explicit rejections, and empty/malformed responses.
- Offline integration ran in clean Ubuntu 24.04 as UID/GID 65534 with networking disabled and release mounted read-only. It checks generated identity independence/persistence, no-export setup, optional imports, orphan-state rejection, profile permissions/isolation/traversal, symlinks, locking across native exec, and relocation to a path containing spaces.
- Actual CLI `connect` ran in clean Ubuntu with the existing generated diagnostic profile after asserting no `push.plist` existed. It obtained a fresh push certificate, established the APNs connection, and saved push state. No Mac export, account password, or copied push identity was used.
- A second process reconnected successfully. The complete saved push-state file was byte-for-byte unchanged, including its identity and token. No account registration or messages were sent.
- All 20 signing assets reproduce byte-for-byte from the pinned constants using `tools/materialize-macos-signer.py`. The license, source constants and vectors accompany them.
- Earlier checks on the same generated profile completed machine provisioning (`provisioned: true`), passed `doctor`, produced a **517-byte NAC validation payload**, and generated local authentication headers with networking disabled.
- Offline setup installed bundled Unicorn 2.1.4 using `--no-index`. The generic official Apple iTunes/CoreADI download, pinned hashes, extraction, and offline initialization were verified earlier. Only public downloaded runtime assets were reused; Apple binaries and provisioned state are not distributed.
- Runtime baseline remains **x86_64 Linux, glibc >=2.39**, verified on Ubuntu 24.04. Package inputs exclude account state, caches, personal bot code and repository metadata.

## Not verified

- Agent-run password/2FA login, incoming-message receipt and delivery/read receipts. The user performed account login and reported messaging success. Explicitly authorized diagnostic sends use the existing VM account; no credentials were entered by the agent.
- Native macOS, native Windows, ARM Linux, older glibc or WSL2 end-to-end behavior.
- Modern pair-tetra/PQ3 support; this work does not add a new messaging protocol implementation.

## Reproduce

With documented compiler prerequisites: `python3 tools/build.py --test` and `python3 tools/build.py --activation-tests`. The upstream manual network proxy test remains opt-in behind `proxy-integration-test` and ignored by default; its private operator certificates are not distributed.

```sh
docker build -f tools/test.Dockerfile -t imessage-portable-test:ubuntu24 .
docker run --rm --network none --user 65534:65534 -e HOME=/tmp -v "$PWD:/release:ro" imessage-portable-test:ubuntu24
```

For a live credential-free check, run `./imessage setup`, then `./imessage connect` twice using the same profile. These contact Apple; do not delete working state to repeat activation. Run `sha256sum -c SHA256SUMS` to verify packaged files.
