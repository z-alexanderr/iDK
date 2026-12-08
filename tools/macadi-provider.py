#!/usr/bin/env python3
"""PC-local macOS CoreADI emulator adapter. Never accepts account credentials."""
import contextlib
import json
import os
from pathlib import Path
import plistlib
import sys
import uuid

os.umask(0o077)
ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT.parent / "vendor/macadi/tools/machoadi"))
from mac_anisette import MacAnisette


def main():
    if len(sys.argv) != 2 or sys.argv[1] not in ("provision", "headers"):
        raise SystemExit("Usage: macadi-provider.py provision|headers")
    state = Path(os.environ.get("IMESSAGE_STATE_DIR", ROOT.parent / "state"))
    directory = state / "macadi"
    directory.mkdir(mode=0o700, parents=True, exist_ok=True)
    identity_file = directory / "identity.json"
    if not identity_file.exists():
        if sys.argv[1] != "provision":
            raise SystemExit("Mac ADI is not provisioned")
        with (state / "hardware.plist").open("rb") as f:
            config = plistlib.load(f)
        hw = config["inner"]
        identity = {
            "device_id": config["device_id"].upper(),
            "local_user_uuid": uuid.uuid4().hex.upper(),
            "client_info": f'<{hw["product_name"]}> <macOS;{config["version"]};{hw["os_build_num"]}> <com.apple.AuthKit/1 (com.apple.akd/1.0)>',
            "host_uuid": hw["platform_uuid"].replace("-", "").lower(),
            "serial": hw["platform_serial_number"],
            "routing": None,
        }
        with identity_file.open("x") as f:
            json.dump(identity, f)
    with contextlib.redirect_stdout(sys.stderr):
        provider = MacAnisette(directory, log=False)
        if sys.argv[1] == "provision":
            if not provider.is_provisioned():
                provider.provision()
            result = {"provisioned": provider.is_provisioned()}
        else:
            result = provider.headers()
    print(json.dumps(result))


if __name__ == "__main__":
    main()
