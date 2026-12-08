#!/usr/bin/env python3
"""Offline integration tests: no Apple sign-in, message sends, or real identities."""
import base64
import fcntl
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]


class PortableTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix='imessage-portable-test-')
        self.addCleanup(self.temp.cleanup)
        self.work = Path(self.temp.name)
        self.state = self.work / 'private profile'
        self.env = os.environ.copy()
        self.env.update(IMESSAGE_STATE_DIR=str(self.state), HOME=str(self.work), PYTHONDONTWRITEBYTECODE='1')
        for name in ['IMESSAGE_CREDENTIALS_FILE', 'PYTHONPATH']:
            self.env.pop(name, None)

    def cli(self, *args, root=ROOT):
        return subprocess.run([str(root / 'imessage'), *args], cwd=self.work, env=self.env, text=True, capture_output=True)

    def fixture(self, serial='SYNTHETIC-TEST-ONLY'):
        data = dict(product_name='MacBookPro13,2', io_mac_address=[0,1,2,3,4,5],
                    platform_serial_number=serial, platform_uuid='00000000-0000-4000-8000-000000000001',
                    root_disk_uuid='00000000-0000-4000-8000-000000000002', board_id='Mac-TEST-ONLY',
                    os_build_num='22C65', os_version='13.1', rom=[0,1,2,3,4,5], mlb='TEST-ONLY',
                    platform_serial_number_enc=[], platform_uuid_enc=[], root_disk_uuid_enc=[], rom_enc=[], mlb_enc=[])
        path = self.work / 'hardware.b64'
        path.write_bytes(base64.b64encode(json.dumps(data).encode()))
        return path

    def import_hardware(self, file=None):
        self.state.mkdir(mode=0o700, exist_ok=True)
        env = self.env | {'IMESSAGE_PROJECT_DIR':str(ROOT)}
        return subprocess.run([str(ROOT / 'bin/imessage-client'), 'init-hardware', str(file or self.fixture())],
                              cwd=self.work, env=env, text=True, capture_output=True)

    def generate_device(self):
        self.state.mkdir(mode=0o700, exist_ok=True)
        return subprocess.run([str(ROOT / 'bin/imessage-client'), 'init-device'], cwd=self.work,
            env=self.env | {'IMESSAGE_PROJECT_DIR': str(ROOT)}, text=True, capture_output=True)

    def test_generated_identity_is_private_stable_and_distinct_between_profiles(self):
        result = self.generate_device()
        self.assertEqual(result.returncode, 0, result.stderr)
        path = self.state / 'hardware.plist'
        self.assertEqual(path.stat().st_mode & 0o777, 0o600)
        first = path.read_bytes()
        self.assertEqual(self.generate_device().returncode, 0)
        self.assertEqual(path.read_bytes(), first)
        a = plistlib.loads(first)
        self.state = self.work / 'another profile'
        self.env['IMESSAGE_STATE_DIR'] = str(self.state)
        self.assertEqual(self.generate_device().returncode, 0)
        b = plistlib.loads((self.state / 'hardware.plist').read_bytes())
        self.assertNotEqual(a['device_id'], b['device_id'])
        for name in ['platform_serial_number', 'platform_uuid', 'root_disk_uuid', 'rom', 'mlb']:
            self.assertNotEqual(a['inner'][name], b['inner'][name])
            self.assertTrue(a['inner'][name + '_enc'])
        self.assertFalse((self.state / 'account.plist').exists())

    def test_generation_preserves_imported_device_identity(self):
        self.assertEqual(self.import_hardware().returncode, 0)
        path = self.state / 'hardware.plist'
        first = path.read_bytes()
        self.assertEqual(self.generate_device().returncode, 0)
        self.assertEqual(path.read_bytes(), first)

    def test_generation_refuses_orphaned_authentication_state(self):
        self.state.mkdir(mode=0o700)
        for name in ['account.plist', 'push.plist', 'keystore.plist', 'macadi']:
            marker = self.state / name
            marker.touch()
            result = self.generate_device()
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('existing authentication state', result.stderr)
            self.assertFalse((self.state / 'hardware.plist').exists())
            marker.unlink()

    def test_help_and_doctor_do_not_create_profile(self):
        self.assertEqual(self.cli('--help').returncode, 0)
        report = self.cli('doctor')
        self.assertEqual(report.returncode, 1)
        self.assertIn('No network requests', report.stdout)
        self.assertFalse(self.state.exists())

    def test_fresh_login_has_actionable_error(self):
        result = self.cli('login')
        self.assertEqual(result.returncode, 1)
        self.assertIn('setup', result.stderr)

    def test_profile_traversal_is_rejected(self):
        result = self.cli('--profile', '../other', 'doctor')
        self.assertEqual(result.returncode, 1)
        self.assertIn('Profile name', result.stderr)

    def test_import_is_private_and_repeatable_but_cannot_replace_identity(self):
        self.assertEqual(self.import_hardware().returncode, 0)
        path = self.state / 'hardware.plist'
        self.assertEqual(path.stat().st_mode & 0o777, 0o600)
        first = path.read_bytes()
        self.assertEqual(self.import_hardware().returncode, 0)
        self.assertEqual(path.read_bytes(), first)
        result = self.import_hardware(self.fixture(serial='OTHER-SYNTHETIC'))
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(path.read_bytes(), first)
        self.assertFalse((self.state / 'account.plist').exists())

    def test_bad_hardware_does_not_create_config(self):
        file = self.work / 'invalid.b64'
        file.write_text('not base64')
        self.assertNotEqual(self.import_hardware(file).returncode, 0)
        self.assertFalse((self.state / 'hardware.plist').exists())

    def test_lock_blocks_second_client(self):
        self.state.mkdir(mode=0o700)
        with (self.state / 'client.lock').open('w') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            self.assertEqual(self.cli('handles').returncode, 75)

    def test_state_symlink_is_rejected(self):
        target = self.work / 'target'
        target.mkdir(mode=0o755)
        self.state.symlink_to(target)
        self.assertEqual(self.cli('login').returncode, 1)
        self.assertEqual(target.stat().st_mode & 0o777, 0o755)

    def test_named_profiles_use_separate_state_directories(self):
        self.env.pop('IMESSAGE_STATE_DIR')
        self.env['XDG_STATE_HOME'] = str(self.work / 'xdg')
        for name in ['first', 'second']:
            result = self.cli('--profile', name, 'handles')
            self.assertEqual(result.returncode, 1)
            self.assertIn('setup', result.stderr)
            self.assertTrue((self.work / 'xdg/imessage-cli' / name).is_dir())
        self.assertFalse((ROOT / 'state').exists())

    def test_lock_remains_held_after_native_exec(self):
        fake = self.work / 'fake release'
        (fake / 'bin').mkdir(parents=True)
        shutil.copy2(ROOT / 'imessage', fake / 'imessage')
        native = fake / 'bin/imessage-client'
        native.write_text('''#!/usr/bin/env python3
import fcntl, os
with open(os.environ['IMESSAGE_STATE_DIR'] + '/client.lock', 'w') as lock:
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        raise SystemExit(0)
    raise SystemExit(9)
''')
        native.chmod(0o755)
        self.state.mkdir(mode=0o700)
        (self.state / 'hardware.plist').touch()
        self.assertEqual(self.cli('handles', root=fake).returncode, 0)

    def logout_native(self, code=0):
        fake = self.work / 'logout-release'
        (fake / 'bin').mkdir(parents=True, exist_ok=True)
        shutil.copy2(ROOT / 'imessage', fake / 'imessage')
        native = fake / 'bin/imessage-client'
        native.write_text("""#!/usr/bin/env python3
import fcntl, os, pathlib, sys
state = pathlib.Path(os.environ['IMESSAGE_STATE_DIR'])
assert sys.argv[1:] == ['unregister']
assert (state / 'account.plist').is_file(), 'credentials removed before unregister'
with (state / 'client.lock').open('w') as lock:
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        pass
    else:
        raise AssertionError('parent must hold profile lock during remote request')
(state / 'unregister-called').touch()
sys.exit(""" + str(code) + ")\n")
        native.chmod(0o755)
        return fake

    def test_logout_clears_credentials_but_preserves_setup(self):
        self.state.mkdir(mode=0o700)
        secrets = ['account.plist', 'push.plist', 'keystore.plist', 'id-cache.plist',
                   'account.plist.00000000-0000-4000-8000-000000000001.tmp']
        for name in secrets:
            (self.state / name).write_text('synthetic credential')
        for name in ['hardware.plist', 'macadi', 'runtime', 'assets', 'unrelated.txt']:
            (self.state / name).write_text('retain')
        result = self.cli('--logout', root=self.logout_native())
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('Signed out.', result.stdout)
        self.assertTrue((self.state / 'unregister-called').exists())
        for name in secrets:
            self.assertFalse((self.state / name).exists())
        for name in ['hardware.plist', 'macadi', 'runtime', 'assets', 'unrelated.txt']:
            self.assertEqual((self.state / name).read_text(), 'retain')
        self.assertEqual(self.cli('logout').returncode, 0)

    def test_logout_remote_failure_preserves_all_credentials_for_retry(self):
        self.state.mkdir(mode=0o700)
        names = ['account.plist', 'push.plist', 'keystore.plist', 'id-cache.plist']
        for name in names:
            (self.state / name).write_text('keep-' + name)
        fake = self.logout_native(code=1)
        result = self.cli('logout', root=fake)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('credentials retained', result.stderr)
        self.assertNotIn('Signed out.', result.stdout)
        for name in names:
            self.assertEqual((self.state / name).read_text(), 'keep-' + name)
        # Retrying with a successful server result can finish the same logout.
        self.assertEqual(self.cli('logout', root=self.logout_native()).returncode, 0)
        self.assertFalse((self.state / 'account.plist').exists())

    def test_logout_missing_native_preserves_credentials(self):
        self.state.mkdir(mode=0o700)
        (self.state / 'account.plist').write_text('keep')
        fake = self.logout_native()
        (fake / 'bin/imessage-client').unlink()
        self.assertNotEqual(self.cli('--logout', root=fake).returncode, 0)
        self.assertEqual((self.state / 'account.plist').read_text(), 'keep')

    def test_logout_fresh_profile_is_idempotent_and_creates_nothing(self):
        for command in ['logout', '--logout']:
            self.assertEqual(self.cli(command).returncode, 0)
            self.assertFalse(self.state.exists())

    def test_logout_respects_active_profile_lock(self):
        self.state.mkdir(mode=0o700)
        account = self.state / 'account.plist'
        account.write_text('keep')
        with (self.state / 'client.lock').open('w') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            self.assertEqual(self.cli('--logout').returncode, 75)
            self.assertEqual(account.read_text(), 'keep')

    def test_logout_rejects_account_symlink_without_touching_target(self):
        self.state.mkdir(mode=0o700)
        target = self.work / 'external-credentials'
        target.write_text('external')
        (self.state / 'account.plist').symlink_to(target)
        self.assertNotEqual(self.cli('logout', root=self.logout_native()).returncode, 0)
        self.assertTrue((self.state / 'account.plist').is_symlink())
        self.assertFalse((self.state / 'unregister-called').exists())
        self.assertEqual(target.read_text(), 'external')

    def test_logout_rejects_symlinked_push_state_without_touching_target(self):
        self.state.mkdir(mode=0o700)
        (self.state / 'account.plist').write_text('synthetic')
        target = self.work / 'external-push'
        target.write_text('external')
        (self.state / 'push.plist').symlink_to(target)
        result = self.cli('logout', root=self.logout_native())
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('symlinked state file', result.stderr)
        self.assertTrue((self.state / 'push.plist').is_symlink())
        self.assertTrue((self.state / 'account.plist').exists())
        self.assertFalse((self.state / 'unregister-called').exists())
        self.assertEqual(target.read_text(), 'external')

    def test_logout_only_clears_selected_profile(self):
        self.env.pop('IMESSAGE_STATE_DIR')
        self.env['XDG_STATE_HOME'] = str(self.work / 'xdg')
        base = self.work / 'xdg/imessage-cli'
        for name in ['first', 'second']:
            (base / name).mkdir(parents=True)
            (base / name / 'account.plist').write_text('synthetic')
        self.assertEqual(self.cli('--profile', 'first', '--logout', root=self.logout_native()).returncode, 0)
        self.assertFalse((base / 'first/account.plist').exists())
        self.assertTrue((base / 'second/account.plist').exists())

    def test_logout_rejects_extra_arguments_before_deleting(self):
        self.state.mkdir(mode=0o700)
        (self.state / 'account.plist').write_text('keep')
        for args in [('logout', 'everything'), ('--logout', 'send')]:
            self.assertNotEqual(self.cli(*args).returncode, 0)
            self.assertEqual((self.state / 'account.plist').read_text(), 'keep')
        (self.state / 'keystore.plist').mkdir()
        self.assertNotEqual(self.cli('logout').returncode, 0)
        self.assertEqual((self.state / 'account.plist').read_text(), 'keep')

    def test_offline_setup_and_relocation(self):
        relocated = self.work / 'relocated release with spaces'
        relocated.mkdir()
        for name in ['imessage', 'bin', 'lib', 'wheels', 'tools', 'vendor']:
            source = ROOT / name
            if source.is_dir():
                shutil.copytree(source, relocated / name)
            elif source.exists():
                shutil.copy2(source, relocated / name)
        result = self.cli('setup', '--offline', root=relocated)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn('No Mac or hardware export used', result.stdout)
        self.assertTrue((self.state / 'runtime/bin/python').exists())
        self.assertEqual(self.state.stat().st_mode & 0o777, 0o700)
        # Import and instantiate the emulator using only release contents.
        check = subprocess.run(
            [str(self.state / 'runtime/bin/python'), '-c',
             'import sys; sys.path.insert(0, sys.argv[1]); import mac_anisette; gsa=mac_anisette.GSA(mac_anisette.Device("TEST")); assert gsa._ctx.check_hostname',
             str(relocated / 'vendor/macadi/tools/machoadi')], env=self.env, capture_output=True)
        self.assertEqual(check.returncode, 0, check.stderr.decode())
        self.assertFalse((self.state / 'account.plist').exists())


if __name__ == '__main__':
    unittest.main(verbosity=2)
