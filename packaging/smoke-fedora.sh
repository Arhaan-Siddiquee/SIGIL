#!/usr/bin/env bash
# Invoked inside the disposable Fedora container. The release directory is read-only.
set -euo pipefail
test -f /etc/fedora-release
cat /etc/fedora-release
cpu=$(uname -m)
[[ "$cpu" == "aarch64" || "$cpu" == "x86_64" ]]
dnf -q -y install /packages/*linux-"$cpu".rpm
rpm -V sigil-editor
test -s /usr/share/applications/sigil-editor.desktop
test -s /usr/share/icons/hicolor/scalable/apps/sigil-editor.svg
test "$(sigil-editor --version)" = "SIGIL $VERSION"
echo "Installed and verified SIGIL $VERSION"
dnf -q -y remove sigil-editor
test ! -e /usr/bin/sigil-editor
echo 'Removed SIGIL'
