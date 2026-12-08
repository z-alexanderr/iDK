#!/usr/bin/env bash
# iDK installer: download the pinned release and run its setup.
#
#   curl -fsSL https://raw.githubusercontent.com/z-alexanderr/iDK/main/setup.sh | bash
#
# Environment:
#   IDK_VERSION   release tag to install (default: v0.5.1-no-mac-preview)
#   IDK_DIR       install directory  (default: ~/.local/share/idk)
#   IDK_PROFILE   profile to set up  (default: default)
#
# Setup generates your device identity and provisions local authentication.
# It does not sign in, and it never sees your Apple password: run
# `imessage login` yourself afterwards.
set -euo pipefail

REPO="z-alexanderr/iDK"
VERSION="${IDK_VERSION:-v0.5.1-no-mac-preview}"
DIR="${IDK_DIR:-$HOME/.local/share/idk}"
PROFILE="${IDK_PROFILE:-default}"

# Extra identity: the release asset must be the one this script was written
# for. Bump these two together when the release changes.
PINNED_VERSION="v0.5.1-no-mac-preview"
PINNED_SHA256="fd2fa31f876ed8be6432826cb507c6173e5b9730f6ec641684b69e4e821cc683"

say() { printf 'iDK: %s\\n' "$*"; }
die() { printf 'iDK: %s\\n' "$*" >&2; exit 1; }
warn() { printf 'iDK: warning: %s\\n' "$*" >&2; }

# --- preflight, before a single byte is downloaded -------------------------
[ "$(uname -s)" = "Linux" ] || die "this build runs on Linux only; on Windows use an x86_64 WSL2 distribution."
case "$(uname -m)" in
  x86_64|amd64) ;;
  *) die "this build is x86_64 only; detected $(uname -m)." ;;
esac

PYTHON=""
for candidate in python3 python; do
  if command -v "$candidate" >/dev/null 2>&1 \
     && "$candidate" -c 'import sys; raise SystemExit(0 if sys.version_info >= (3, 10) else 1)' 2>/dev/null; then
    PYTHON=$candidate
    break
  fi
done
[ -n "$PYTHON" ] || die "Python 3.10 or newer is required."

"$PYTHON" -c 'import venv' 2>/dev/null \
  || die "Python venv support is missing. Ubuntu/Debian: sudo apt install python3-venv"

missing=""
for tool in curl tar 7z; do
  command -v "$tool" >/dev/null 2>&1 || missing="$missing $tool"
done
if [ -n "$missing" ]; then
  die "missing tools:$missing. Ubuntu/Debian: sudo apt install curl p7zip-full"
fi

# --- download ---------------------------------------------------------------
ASSET="imessage-cli-linux-x86_64-$VERSION.tar.gz"
ARCHIVE="$DIR/download.tar.gz"
API="https://api.github.com/repos/$REPO"

mkdir -p "$DIR"
TOKEN="${GH_TOKEN:-${GITHUB_TOKEN:-}}"
if [ -n "$TOKEN" ]; then
  say "downloading $VERSION with the token from your environment"
  # Resolve the asset id first: a release holds several files.
  asset_id=$(curl -fsSL -H "Authorization: Bearer $TOKEN" \
    "$API/releases/tags/$VERSION" \
    | "$PYTHON" -c 'import json,sys
try:
    data = json.load(sys.stdin)
except ValueError:
    sys.exit("the token in GH_TOKEN was rejected; run gh auth login, or unset it")
tag = sys.argv[1]
match = [x for x in data.get("assets", []) if x["name"] == tag]
print(match[0]["id"] if match else "")' "$ASSET") \
    || die "could not query release $VERSION."
  [ -n "$asset_id" ] || die "release $VERSION has no asset named $ASSET."
  curl -fsSL --retry 3 --retry-delay 2 \
    -H "Authorization: Bearer $TOKEN" -H "Accept: application/octet-stream" \
    -o "$ARCHIVE.part" "$API/releases/assets/$asset_id" \
    || die "download failed; check that the token in GH_TOKEN is valid and has access to $REPO."
elif command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1; then
  say "downloading $VERSION with your gh sign-in"
  rm -f "$ARCHIVE.part"
  gh release download -R "$REPO" "$VERSION" --pattern "$ASSET" --clobber -O "$ARCHIVE.part" \
    || die "gh could not download $VERSION."
else
  say "downloading $VERSION (appx. 37 MB)"
  curl -fsSL --retry 3 --retry-delay 2 \
    -o "$ARCHIVE.part" "https://github.com/$REPO/releases/download/$VERSION/$ASSET" \
    || die "download failed. This repository is private for now, so the browser URL is not public: run 'gh auth login' or export GH_TOKEN."
fi
mv -f "$ARCHIVE.part" "$ARCHIVE"

# --- verify -----------------------------------------------------------------
if [ "$VERSION" = "$PINNED_VERSION" ]; then
  actual=$("$PYTHON" -c 'import hashlib,sys
h = hashlib.sha256()
with open(sys.argv[1], "rb") as f:
    for chunk in iter(lambda: f.read(1 << 20), b""):
        h.update(chunk)
print(h.hexdigest())' "$ARCHIVE")
  [ "$actual" = "$PINNED_SHA256" ] \
    || die "checksum mismatch for $VERSION (got $actual). Refusing to install."
  say "checksum verified"
else
  warn "$VERSION is not the pinned release; installing it only because you asked for it by name."
fi

# --- unpack -----------------------------------------------------------------
say "unpacking into $DIR"
tar -xzf "$ARCHIVE" -C "$DIR" --strip-components=1
rm -f "$ARCHIVE"
[ -x "$DIR/imessage" ] || die "the archive did not contain the imessage launcher."

# --- set up -----------------------------------------------------------------
say "running setup"
echo "      This generates your device identity and downloads Apple's CoreADI"
echo "      asset (appx. 275 MB). It does not sign in."
echo
cd "$DIR"
if [ "$PROFILE" = "default" ]; then
  ./imessage setup
  launcher="./imessage"
else
  ./imessage --profile "$PROFILE" setup
  launcher="./imessage --profile $PROFILE"
fi

echo
say "setup complete; launcher at $DIR/imessage"
echo
echo "      Next:  cd $DIR && $launcher login    (you type your own password and 2FA code)"
echo "      Then:  $launcher handles"
