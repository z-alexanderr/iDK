#!/usr/bin/env python3
"""Package only release inputs, never a user's account/profile or build cache."""
import hashlib
from pathlib import Path
import tarfile

ROOT = Path(__file__).resolve().parents[1]
ALLOW = {'imessage', 'README.md', 'NOTICE.md', 'VERIFICATION.md', 'DEPENDENCIES.json',
         'BUILD-METADATA.json', 'bin', 'src', 'tools', 'vendor', 'wheels', 'licenses'}
SKIP = {'target', '.git', '__pycache__', '.DS_Store'}
PRIVATE = {'hardware.b64', 'hardware.plist', 'account.plist', 'push.plist', 'keystore.plist',
           'id-cache.plist', 'identity.json', 'state.plist', 'login-credentials', 'bot-history.plist'}


def main():
    files = []
    for path in sorted(ROOT.rglob('*')):
        relative = path.relative_to(ROOT)
        if relative.parts[0] not in ALLOW or any(part in SKIP for part in relative.parts):
            continue
        if path.is_symlink():
            raise SystemExit('Refusing to package a symlink: ' + str(relative))
        if path.is_file():
            if path.name in PRIVATE or path.suffix == '.b64':
                raise SystemExit('Refusing a private-state filename: ' + str(relative))
            files.append(path)
    required = [ROOT / 'bin/imessage-client', ROOT / 'VERIFICATION.md']
    if not all(path in files for path in required):
        raise SystemExit('Build and verify the release before packaging.')
    manifest = ROOT / 'SHA256SUMS'
    manifest.write_text(''.join(hashlib.sha256(p.read_bytes()).hexdigest() + '  ' + str(p.relative_to(ROOT)) + '\n' for p in files))
    archive = ROOT.parent / 'imessage-cli-linux-x86_64-v0.5.1-no-mac-preview.tar.gz'
    with tarfile.open(archive, 'w:gz', compresslevel=6) as tar:
        for path in files + [manifest]:
            info = tar.gettarinfo(str(path), arcname='imessage-cli-portable/' + str(path.relative_to(ROOT)))
            info.uid = info.gid = 0
            info.uname = info.gname = ''
            with path.open('rb') as stream:
                tar.addfile(info, stream)
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    archive.with_suffix(archive.suffix + '.sha256').write_text(digest + '  ' + archive.name + '\n')
    print(f'Packaged {len(files)} files; {archive.stat().st_size:,} bytes; SHA-256 {digest}')


if __name__ == '__main__':
    main()
