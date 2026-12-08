# Standalone Mac activation software identities

Source: Dadoum, apple-crates APS, commit `b6e2ac2e5eb971fed221e298a043d6a61402645b`.
Canonical repository: https://tangled.org/dadoum.zone/apple-crates
Source paths: `aps/src/macos_signer/constants.rs` and `vectors.rs` (retained verbatim).
Declared upstream license: LGPL-2.1-or-later (`aps/Cargo.toml`).

These are common software signing identities recovered from macOS apsd, not a user's hardware identity or account keys. The device identity and newly issued push key remain private per-profile state.

`tools/materialize-macos-signer.py` deterministically converts the supplied RSA primes to standard PKCS#1 DER and concatenates each public certificate with its authority chain. `assets/` is generated from the retained source, with no Mac access needed. The CLI signs with OpenSSL and tests its output against all thirteen upstream native vectors and all ten public certificates. No Apple library or emulator is needed for activation signing.
