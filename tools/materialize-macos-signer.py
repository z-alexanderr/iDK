#!/usr/bin/env python3
"""Reproduce public software signer assets from pinned upstream constants; no host state."""
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1] / 'vendor/macos-activation-signer'


def tlv(tag, payload):
    length = len(payload)
    if length < 128:
        encoded = bytes([length])
    else:
        count = (length.bit_length() + 7) // 8
        encoded = bytes([0x80 + count]) + length.to_bytes(count, 'big')
    return bytes([tag]) + encoded + payload


def integer(value):
    payload = value.to_bytes(max(1, (value.bit_length() + 7) // 8), 'big')
    return tlv(2, (b'\x00' if payload[0] & 128 else b'') + payload)


def decode(array):
    return bytes(int(x, 16) for x in re.findall(r'0x([0-9a-fA-F]{2})', array))


def main():
    source = (ROOT / 'constants.rs').read_text()
    identities = re.findall(r'SigningIdentity \{\s*p: \[(.*?)\],\s*q: \[(.*?)\],\s*certificate: &\[(.*?)\],\s*\}', source, re.S)
    if len(identities) != 10:
        raise ValueError('Expected the pinned ten software identities')
    chain = decode(re.search(r'CERTIFICATE_AUTHORITY_CHAIN: &\[u8\] = &\[(.*?)\];', source, re.S)[1])
    assets = ROOT / 'assets'
    assets.mkdir(exist_ok=True)
    for index, (p, q, cert) in enumerate(identities):
        p, q = int.from_bytes(decode(p), 'big'), int.from_bytes(decode(q), 'big')
        e = 65537
        d = pow(e, -1, (p - 1) * (q - 1))
        key = tlv(0x30, b''.join(integer(n) for n in [0, p*q, e, d, p, q, d % (p-1), d % (q-1), pow(q, -1, p)]))
        (assets / f'{index}.der').write_bytes(key)
        (assets / f'{index}.crt').write_bytes(decode(cert) + chain)
    print('Materialized ten public software signer pairs; no device/account state read.')


if __name__ == '__main__':
    main()
