#!/usr/bin/env python3
"""One-time, local hardware export. No Apple account tokens or message history."""
import argparse
import base64
import hashlib
import json
import os
import platform
import plistlib
import re
import subprocess


def command(*args):
    return subprocess.check_output(args, stderr=subprocess.PIPE, timeout=20)


def nodes(tree):
    if isinstance(tree, list):
        for node in tree:
            yield from nodes(node)
    elif isinstance(tree, dict):
        yield tree
        yield from nodes(tree.get('IORegistryEntryChildren', []))


def text(value):
    if isinstance(value, bytes):
        return value.rstrip(b'\0').decode('utf-8')
    if isinstance(value, str):
        return value
    raise ValueError('Missing or unsupported hardware string')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', required=True)
    args = parser.parse_args()
    if platform.system() != 'Darwin':
        raise ValueError('Run the one-time export on your Mac')
    tree = list(nodes(plistlib.loads(command('ioreg', '-a', '-l', '-p', 'IODeviceTree'))))
    service = list(nodes(plistlib.loads(command('ioreg', '-a', '-r', '-c', 'IOPlatformExpertDevice', '-d', '1'))))
    all_nodes = service + tree

    def find(key):
        for node in all_nodes:
            if key in node:
                return node[key]
        raise ValueError('Required hardware property unavailable: ' + key)

    model = command('sysctl', '-n', 'hw.model').decode().strip()
    board = find('board-id')
    if platform.machine() == 'arm64':
        if isinstance(board, int):
            board = 'Mac-' + board.to_bytes(4, 'little').hex()
        elif isinstance(board, bytes):
            board = 'Mac-' + board.hex()
        else:
            raise ValueError('Unexpected Apple Silicon board-id representation')
        rom = hashlib.sha256(find('unique-chip-id')).digest()[-6:]
        mlb = text(find('mlb-serial-number'))
    else:
        board = text(board)
        rom = find('4D1EDE05-38C7-4A6A-9CC6-4BCCA8B38C14:ROM')
        mlb = text(find('4D1EDE05-38C7-4A6A-9CC6-4BCCA8B38C14:MLB'))
    mac = re.search(rb'ether\s+([0-9a-f:]{17})', command('ifconfig', 'en0'))
    if not mac:
        raise ValueError('No en0 hardware address')
    disk = plistlib.loads(command('diskutil', 'info', '-plist', '/'))
    root_uuid = disk.get('VolumeUUID')
    if not root_uuid:
        raise ValueError('No root volume UUID')
    hw = dict(os_version=platform.mac_ver()[0], product_name=model, io_mac_address=list(bytes.fromhex(mac[1].decode().replace(':',''))),
              platform_serial_number=text(find('IOPlatformSerialNumber')),
              platform_uuid=text(find('IOPlatformUUID')), root_disk_uuid=root_uuid,
              board_id=board, os_build_num=command('sysctl','-n','kern.osversion').decode().strip(),
              rom=list(rom), mlb=mlb)
    missing = []
    for name, prop in [('platform_serial_number_enc','Gq3489ugfi'), ('platform_uuid_enc','Fyp98tpgj'),
                       ('root_disk_uuid_enc','kbjfrfpoJU'), ('rom_enc','oycqAZloTNDm'), ('mlb_enc','abKPld1EcMni')]:
        try:
            hw[name] = list(find(prop))
        except ValueError:
            hw[name] = []
            missing.append(name)
    # Absence is preserved, never filled with invented device identifiers.
    raw = base64.b64encode(json.dumps(hw).encode())
    fd = os.open(args.output, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, 'wb') as stream:
        stream.write(raw)
    print(json.dumps({'exported':True, 'model':model, 'missing_obfuscated_fields':missing,
                      'registration_verified':False}))


if __name__ == '__main__':
    main()
