#!/usr/bin/env python3
"""Build the native client from this source tree.

Set IMESSAGE_BUILD_ENV to the venv used for the build when cmake is not on
PATH; the vendored unicorn-engine-sys build script needs it."""
import os
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
workspace = ROOT / 'vendor/rustpush'
features = 'remote-anisette-v3'
env = os.environ.copy()
if env.get('IMESSAGE_BUILD_ENV'):
    env['PATH'] = str(Path(env['IMESSAGE_BUILD_ENV']) / 'bin') + os.pathsep + env['PATH']

mode = sys.argv[1:]
if mode == ['--test']:
    args = ['cargo', 'test', '--locked', '--release', '--bin', 'imessage-portable', '--features', features]
elif mode == ['--activation-tests']:
    args = ['cargo', 'test', '--locked', '--release', '--lib', 'activation_', '--features', features]
elif mode == ['--logout-tests']:
    args = ['cargo', 'test', '--locked', '--release', '--lib', 'logout_', '--features', features]
else:
    args = ['cargo', 'build', '--locked', '--release', '--bin', 'imessage-portable', '--features', features]
subprocess.run(args, cwd=workspace, env=env, check=True)
if mode:
    raise SystemExit(0)
target = Path(env.get('CARGO_TARGET_DIR', workspace / 'target'))
(ROOT / 'bin').mkdir(exist_ok=True)
shutil.copy2(target / 'release/imessage-portable', ROOT / 'bin/imessage-client')
subprocess.run(['strip', str(ROOT / 'bin/imessage-client')], check=True)
print('Wrote', ROOT / 'bin/imessage-client')
