#!/bin/sh
# Installs the Astreo of this folder for you alone, or takes it away with --remove. A copy
# installed this way keeps itself up to date. Your tasks and settings are never touched.
set -eu
from=$(cd "$(dirname "$0")" && pwd)
data=${XDG_DATA_HOME:-$HOME/.local/share}
program=$HOME/.local/lib/astreo
command=$HOME/.local/bin/astreo

if [ "${1:-}" = --remove ]; then
	config=${XDG_CONFIG_HOME:-$HOME/.config}
	unit=$config/systemd/user/astreo.service
	# The service that keeps this copy serving, and not that of another one.
	if grep -qsF "\"$program/astreo\"" "$unit"; then
		systemctl --user stop astreo.service 2>/dev/null || true
		rm -f "$unit" "$config/systemd/user/default.target.wants/astreo.service"
		systemctl --user daemon-reload 2>/dev/null || true
	fi
	if grep -qsF "\"$program/astreo\"" "$config/autostart/astreo.desktop"; then
		rm -f "$config/autostart/astreo.desktop"
	fi
	rm -rf "$program"
	rm -f "$command" "$data/applications/astreo.desktop" \
		"$data/metainfo/astreo.metainfo.xml" "$data"/icons/hicolor/*/apps/astreo.png
	echo "Astreo is removed."
	exit 0
fi

mkdir -p "$program" "$HOME/.local/bin" "$data/applications" "$data/metainfo"
cp "$from/LICENSE" "$from/notices.txt" "$from/bwrap.apparmor" "$from/install.sh" "$program/"
: >"$program/self-update"
# The menu of the desktop may not have ~/.local/bin in its PATH.
sed "s|^Exec=astreo |Exec=\"$program/astreo\" |" "$from/share/applications/astreo.desktop" \
	>"$data/applications/astreo.desktop"
cp "$from/share/metainfo/astreo.metainfo.xml" "$data/metainfo/"
cp -R "$from/share/icons" "$data/"
# Renamed into place, as an Astreo that is running can't be written over; and the last, as it is
# what says which version is here.
cp "$from/astreo" "$program/astreo.new"
sync "$program/astreo.new"
mv -f "$program/astreo.new" "$program/astreo"
ln -sfn "$program/astreo" "$command"
echo "Astreo is installed: it is in your applications, and as $command."
if ! command -v bwrap >/dev/null; then
	echo "Install bubblewrap with your package manager: without it no task can be fenced in."
elif ! bwrap --unshare-all --ro-bind / / true 2>/dev/null; then
	echo "Your system does not let bubblewrap make namespaces, so no task can be fenced in."
	echo "On Ubuntu, this allows it:"
	echo "  sudo install -m 644 \"$program/bwrap.apparmor\" /etc/apparmor.d/astreo-bwrap &&"
	echo "    sudo apparmor_parser --replace /etc/apparmor.d/astreo-bwrap"
fi
