#!/usr/bin/env bash
# iDK installer: download the pinned release and run its setup.
#
#   curl -fsSL https://raw.githubusercontent.com/z-alexanderr/iDK/main/setup.sh | bash
#
# Environment:
#   IDK_VERSION   release tag to install (default: v0.5.1-no-mac-preview)
#   IDK_DIR       install directory  (default: ~/.local/share/idk)
#   IDK_PROFILE   profile to set up  (default: default)
#   IDK_UI        auto | rich | plain  (default: auto)
#
# Setup generates your device identity and provisions local authentication.
# It does not sign in, and it never sees your Apple password: run
# `imessage login` yourself afterwards.

# Piped into bash, this file is read from stdin while setup also reads stdin,
# so re-exec from a temporary copy to keep both from fighting over it.
if [ -z "${IDK_SELF:-}" ] && [ ! -t 0 ]; then
  self=$(mktemp "${TMPDIR:-/tmp}/idk-setup.XXXXXX") || { echo "iDK: cannot create a temporary file" >&2; exit 1; }
  cat > "$self" || { rm -f "$self"; echo "iDK: could not read the installer" >&2; exit 1; }
  IDK_SELF=$self exec bash "$self" "$@"
fi
trap 'rm -f "${IDK_SELF:-}"' EXIT

set -euo pipefail

REPO="z-alexanderr/iDK"
VERSION="${IDK_VERSION:-v0.5.1-no-mac-preview}"
DIR="${IDK_DIR:-$HOME/.local/share/idk}"
PROFILE="${IDK_PROFILE:-default}"

# Extra identity: the release asset must be the one this script was written
# for. Bump these two together when the release changes.
PINNED_VERSION="v0.5.1-no-mac-preview"
PINNED_SHA256="fd2fa31f876ed8be6432826cb507c6173e5b9730f6ec641684b69e4e821cc683"

# --- output -----------------------------------------------------------------
# Rich mode: colours, a step checklist, and a small progress meter while the
# package manager or the download runs. Plain mode: same information, no
# escapes, no cursor tricks, one short line per step.
if [ -z "${IDK_UI:-}" ]; then
  if [ -t 1 ] && [ -t 2 ] && [ "${TERM:-dumb}" != "dumb" ] && [ -z "${NO_COLOR:-}" ] \
     && [ "${CI:-}" != "true" ] && command -v tput >/dev/null 2>&1 \
     && [ "$(tput colors 2>/dev/null || echo 0)" -ge 8 ]; then
    IDK_UI=rich
  else
    IDK_UI=plain
  fi
fi
[ "$IDK_UI" = "rich" ] || IDK_UI=plain

if [ "$IDK_UI" = "rich" ]; then
  B=$'\033[1m'; D=$'\033[2m'; R=$'\033[0m'
  GREEN=$'\033[32m'; RED=$'\033[31m'; YELLOW=$'\033[33m'; CYAN=$'\033[36m'
  TICK="${GREEN}✓${R}"
else
  B=''; D=''; R=''; GREEN=''; RED=''; YELLOW=''; CYAN=''
  TICK="[ok]"
fi

say()  { printf 'iDK: %s\n' "$*"; }
step()  { printf '%s %s\n' "$TICK" "$*"; }
info()  { printf '    %s%s%s\n' "$D" "$*" "$R"; }
warn()  { printf 'iDK: %swarning:%s %s\n' "$YELLOW" "$R" "$*" >&2; }
die()   { printf 'iDK: %serror:%s %s\n' "$RED" "$R" "$*" >&2; exit 1; }

# Run a command with a live progress meter. Only used in rich mode; in plain
# mode the command's own output goes straight to the terminal.
# Runs the command in a subshell so its failure cannot trip set -e.
spin() {
  local label=$1; shift
  local log; log=$(mktemp "${TMPDIR:-/tmp}/idk-log.XXXXXX")
  ( "$@" ) >"$log" 2>&1 &
  local pid=$! frames='|/-\' i=0 started; started=$(date +%s)
  while kill -0 "$pid" 2>/dev/null; do
    printf '\r  %s %s %s' "${CYAN}${frames:i++%4:1}${R}" "$label" "$D$(( $(date +%s) - started ))s$R"
    sleep 0.1
  done
  local rc=0
  wait "$pid" || rc=$?
  printf '\r\033[K'
  if [ "$rc" -ne 0 ]; then
    printf '  %s %s\n' "${RED}✗${R}" "$label"
    sed 's/^/    /' "$log" >&2
  fi
  SPIN_OUT=$(cat "$log" 2>/dev/null || true)
  rm -f "$log"
  return "$rc"
}

if [ "$IDK_UI" = "rich" ]; then
  printf '\n  %siDK%s %s— iMessage on Linux, no Mac required%s\n\n' "$B" "$R" "$D" "$R"
fi

# --- preflight, before a single byte is downloaded -------------------------
[ "$(uname -s)" = "Linux" ] || die "this build runs on Linux only; on Windows use an x86_64 WSL2 distribution."
case "$(uname -m)" in
  x86_64|amd64) ;;
  *) die "this build is x86_64 only; detected $(uname -m). See the ARM64 note in the README." ;;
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
step "Python $("$PYTHON" -c 'import platform; print(platform.python_version())')"

# `import venv` succeeds on images that ship the module without ensurepip
# (Debian splits them: python3.12-venv), so test that pip can be seeded.
"$PYTHON" -c 'import ensurepip' 2>/dev/null \
  || die "Python venv support is missing (ensurepip). Ubuntu/Debian: sudo apt install python3-venv"
step "venv support"

missing=""
for tool in curl tar 7z; do
  command -v "$tool" >/dev/null 2>&1 || missing="$missing $tool"
done
if [ -n "$missing" ]; then
  die "missing tools:$missing. Ubuntu/Debian: sudo apt install curl p7zip-full"
fi
step "curl, tar, 7z"

# The build targets glibc 2.39 (Ubuntu 24.04). An older distro ships a loader
# that rejects the binary outright, so check the version before downloading.
glibc=$("$PYTHON" -c 'import os
try:
    print(".".join(str(x) for x in os.confstr("CS_GNU_LIBC_VERSION").split()[1].split(".")))
except Exception:
    print("")' 2>/dev/null)
[ -n "$glibc" ] || glibc=$(getconf GNU_LIBC_VERSION 2>/dev/null | awk '{print $2}')
if [ -n "$glibc" ]; then
  # shellcheck disable=SC2016
  "$PYTHON" -c 'import sys
major, minor = (int(x) for x in sys.argv[1].split(".")[:2])
raise SystemExit(0 if (major, minor) >= (2, 39) else 1)' "$glibc" \
    || die "glibc $glibc is too old; this build needs 2.39 or newer (Ubuntu 24.04+, Debian 13+). On an older release, run an Ubuntu 24.04 container or VM."
  step "glibc $glibc"
else
  warn "could not determine the glibc version; the build needs 2.39 or newer."
fi

# The binary links these at load time. Minimal images can ship glibc and zlib
# but not libatomic, which surfaces later as a cryptic loader error.
[ -n "${LD_LIBRARY_PATH:-}" ] && warn "LD_LIBRARY_PATH is set; it can shadow the libraries below."
missing_libs=""
for lib in libatomic.so.1 libgcc_s.so.1 libm.so.6 libz.so.1 libc.so.6; do
  "$PYTHON" -c 'import ctypes,sys
try:
    ctypes.CDLL(sys.argv[1])
except OSError:
    raise SystemExit(1)' "$lib" 2>/dev/null || missing_libs="$missing_libs $lib"
done
if [ -n "$missing_libs" ]; then
  die "missing runtime libraries:$missing_libs. Ubuntu/Debian: sudo apt install libatomic1 libgcc-s1 zlib1g (minimal images often omit libatomic1)."
fi
step "runtime libraries"

# --- download ---------------------------------------------------------------
ASSET="imessage-cli-linux-x86_64-$VERSION.tar.gz"
ARCHIVE="$DIR/download.tar.gz"
API="https://api.github.com/repos/$REPO"
mkdir -p "$DIR"

fetch_asset() {
  local id
  id=$(curl -fsSL -H "Authorization: Bearer $TOKEN" "$API/releases/tags/$VERSION" \
    | "$PYTHON" -c 'import json,sys
try:
    data = json.load(sys.stdin)
except ValueError:
    sys.exit("the token in GH_TOKEN was rejected; run gh auth login, or unset it")
tag = sys.argv[1]
match = [x for x in data.get("assets", []) if x["name"] == tag]
print(match[0]["id"] if match else "")' "$ASSET") || return 1
  [ -n "$id" ] || { echo "release $VERSION has no asset named $ASSET" >&2; return 1; }
  curl -fsSL --retry 3 --retry-delay 2 -H "Authorization: Bearer $TOKEN" \
    -H "Accept: application/octet-stream" -o "$ARCHIVE.part" "$API/releases/assets/$id"
}

TOKEN="${GH_TOKEN:-${GITHUB_TOKEN:-}}"
if [ -n "$TOKEN" ]; then
  info "using the token from GH_TOKEN (prefer 'gh auth login' where you can)"
  download="fetch_asset"
elif command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1; then
  info "using your gh sign-in"
  download="gh_download"
else
  info "anonymous download"
  download="public_download"
fi

gh_download() {
  rm -f "$ARCHIVE.part"
  gh release download -R "$REPO" "$VERSION" --pattern "$ASSET" --clobber -O "$ARCHIVE.part"
}
public_download() {
  curl -fsSL --retry 3 --retry-delay 2 -o "$ARCHIVE.part" \
    "https://github.com/$REPO/releases/download/$VERSION/$ASSET"
}

info "downloading $VERSION (about 37 MB)"
if [ "$IDK_UI" = "rich" ]; then
  spin "download" "$download" || die "download failed. If the release is private you are not signed in: run 'gh auth login'."
else
  "$download" >/dev/null || die "download failed. If the release is private you are not signed in: run 'gh auth login'."
fi
mv -f "$ARCHIVE.part" "$ARCHIVE"
step "downloaded $VERSION"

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
  step "checksum verified"
else
  warn "$VERSION is not the pinned release; installing it only because you asked for it by name."
fi

# --- unpack -----------------------------------------------------------------
tar -xzf "$ARCHIVE" -C "$DIR" --strip-components=1
rm -f "$ARCHIVE"
[ -x "$DIR/imessage" ] || die "the archive did not contain the imessage launcher."
step "unpacked into $DIR"

# --- set up -----------------------------------------------------------------
info "setup generates your device identity and downloads Apple's CoreADI"
info "asset (about 275 MB). It does not sign in."
printf '\n'

if [ "$PROFILE" = "default" ]; then
  launcher=(./imessage)
  state_dir="${XDG_STATE_HOME:-$HOME/.local/state}/imessage-cli/default"
else
  launcher=(./imessage --profile "$PROFILE")
  state_dir="${XDG_STATE_HOME:-$HOME/.local/state}/imessage-cli/$PROFILE"
fi

rc=0
(cd "$DIR" && "${launcher[@]}" setup) || rc=$?
[ "$rc" -eq 0 ] || die "setup failed. Fix the reported error and rerun this script; it resumes where it stopped."

# --- check ------------------------------------------------------------------
# Everything above can succeed while the part that actually talks to Apple
# is broken. Ask the CoreADI emulator for a set of anisette headers the way
# the client will, and fail here rather than at the first login.
coreadi="$state_dir/assets/coreadi-pkg/rootfs/System/Library/PrivateFrameworks/CoreADI.framework/Versions/A/CoreADI.x86_64"
verify_adi() {
  (cd "$DIR" && env IMESSAGE_PROJECT_DIR="$DIR" IMESSAGE_STATE_DIR="$state_dir" \
     IMESSAGE_PROVIDER_PYTHON="$state_dir/runtime/bin/python3" \
     COREADI_PATH="$coreadi" PYTHONNOUSERSITE=1 PYTHONDONTWRITEBYTECODE=1 \
     "$state_dir/runtime/bin/python3" tools/macadi-provider.py headers)
}
if [ "$IDK_UI" = "rich" ]; then
  adi=""
  spin "Apple identity (CoreADI)" verify_adi && adi=$SPIN_OUT
else
  adi=$(verify_adi 2>/dev/null)
fi
[ -n "$adi" ] || die "setup finished but the CoreADI emulator did not return headers. Run '$DIR/imessage doctor' and open an issue with its output."
case "$adi" in
  *X-Apple-I-MD-M*) ;;
  *) die "setup finished but the CoreADI emulator returned no valid headers. Run '$DIR/imessage doctor'." ;;
esac
step "Apple identity responds"

printf '\n'
if [ "$IDK_UI" = "rich" ]; then
  printf '  %s%sSetup complete.%s\n\n' "$B" "$GREEN" "$R"
fi

# Quote the path only when it needs it, so the printed command stays copy-pasteable.
q=""
case "$DIR" in *[!A-Za-z0-9/._-]*) q="'";; esac
dst="$q$DIR$q/imessage"
plain_dst="$DIR/imessage"
[ -n "$q" ] && plain_dst="'$DIR'/imessage"
printf '  launcher  %s\n' "$dst"
if [ -n "$(ls -A "$DIR/lib" 2>/dev/null)" ]; then
  printf '  native    %s (the launcher points LD_LIBRARY_PATH at it)\n' "$DIR/lib"
fi
printf '  next      %s login\n' "$dst"
info "you type your own password and 2FA code; nothing here sees them"
info "if login reports a problem, run: $plain_dst doctor"

