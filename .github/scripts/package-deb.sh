#!/usr/bin/env bash
# Build a Debian package (.deb) of wfiler from a built Linux binary, for
# Ubuntu, Debian and their derivatives:
#
#   package-deb.sh VERSION ARCH BINARY OUTDIR
#
# VERSION is a Debian version such as 0.2.0 (no leading v), ARCH is amd64 or
# arm64, BINARY is the wfiler executable (the static musl build, so the
# package depends on nothing) and OUTDIR is where wfiler_VERSION_ARCH.deb is
# written. Run from the root of the repository.
#
# Installs wfiler with `sudo apt install ./wfiler_VERSION_ARCH.deb` and
# removes it with `sudo apt remove wfiler`.
set -euo pipefail

version=$1
arch=$2
binary=$3
outdir=$4

case "$arch" in amd64 | arm64) ;; *) echo "unsupported arch: $arch" >&2; exit 1 ;; esac
if ! [[ "$version" =~ ^[0-9][A-Za-z0-9.+~]*$ ]]; then
  echo "not a Debian version: $version" >&2
  exit 1
fi

root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
pkg="$root/wfiler"
doc="$pkg/usr/share/doc/wfiler"

install -d -m 0755 "$pkg/DEBIAN" "$pkg/usr/bin" "$doc/examples"
install -m 0755 "$binary" "$pkg/usr/bin/wfiler"
install -m 0644 README.md README.ja.md "$doc/"
# The example config, and its Japanese version when the repository has it.
install -m 0644 docs/config.example*.toml "$doc/examples/"

# Debian keeps the license of a package in a machine-readable copyright file.
{
  cat <<COPYRIGHT
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: wfiler
Source: https://github.com/tkaw/wfiler

Files: *
License: MIT

License: MIT
COPYRIGHT
  # The license text, each line indented, empty lines written as " .".
  sed -e 's/^$/./' -e 's/^/ /' LICENSE
} > "$doc/copyright"
chmod 0644 "$doc/copyright"

size=$(du -sk --exclude=DEBIAN "$pkg" | cut -f1)
cat > "$pkg/DEBIAN/control" <<CONTROL
Package: wfiler
Version: $version
Architecture: $arch
Maintainer: tkaw <11790911+tkaw@users.noreply.github.com>
Installed-Size: $size
Section: utils
Priority: optional
Homepage: https://github.com/tkaw/wfiler
Description: Fast, lightweight two-pane TUI file manager
 wfiler is a keyboard-driven two-pane file manager for the terminal. It
 aims to keep everyday file work safe: dangerous names are shown
 harmlessly, programs disguised as documents are flagged, and opening a
 program asks first.
CONTROL

mkdir -p "$outdir"
out="$outdir/wfiler_${version}_${arch}.deb"
# xz rather than dpkg's newer zstd default, so that older dpkg versions
# (Debian 11 and earlier) can read the package too.
dpkg-deb --root-owner-group -Zxz --build "$pkg" "$out" > /dev/null
echo "$out"
