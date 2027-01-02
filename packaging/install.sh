#!/bin/sh
# Installs Astreo in a Linux computer for you alone, and keeps it serving your other computers:
#
#   curl -fsSL https://github.com/Ross-cripto/astreo/releases/latest/download/install.sh | sh
#
# Running it again updates. `... | sh -s -- --remove` takes it away. It never asks for sudo.
# The release puts the public key below: nothing is run that it did not sign.

main() {
	set -eu
	umask 022
	KEY='@KEY@'
	releases=${ASTREO_RELEASES:-https://github.com/Ross-cripto/astreo/releases}
	case ${LC_ALL:-${LC_MESSAGES:-${LANG:-}}} in
		es*) spanish=yes ;;
		*) spanish= ;;
	esac

	[ "$(uname -s)" = Linux ] || fail \
		"Astreo for macOS is an app. Download it from $releases/latest" \
		"En macOS, Astreo es una app. Descárgala de $releases/latest"
	case ${HOME:-} in
		/*) ;;
		*) fail "HOME is not set." "Falta HOME." ;;
	esac
	if [ "$(id -u)" = 0 ] && [ -n "${SUDO_USER:-}" ]; then
		fail "Run it without sudo: it installs for you alone." \
			"Ejecútalo sin sudo: se instala solo para ti."
	fi
	program=$HOME/.local/lib/astreo

	case ${1:-} in
		"") ;;
		--remove)
			if [ ! -f "$program/install.sh" ]; then
				say "Astreo is not installed here." "Astreo no está instalado aquí."
				return 0
			fi
			sh "$program/install.sh" --remove
			return
			;;
		*) fail "It only takes --remove." "Solo admite --remove." ;;
	esac

	case $(uname -m) in
		x86_64 | amd64) processor=x86_64 ;;
		aarch64 | arm64) processor=aarch64 ;;
		*) fail "There is no Astreo for this processor: $(uname -m)" \
			"No hay Astreo para este procesador: $(uname -m)" ;;
	esac
	for tool in curl openssl tar sha256sum; do
		command -v "$tool" >/dev/null 2>&1 || {
			say "$tool is needed to install. This installs it:" \
				"Hace falta $tool para instalar. Esto lo instala:"
			package "$tool"
			return 1
		}
	done
	# Without the key there is no telling whose the download is.
	[ "${#KEY}" = 56 ] || fail \
		"This script has no key to check the download with, so it installs nothing." \
		"Este script no lleva la clave para comprobar la descarga, así que no instala nada."

	mkdir -p "$HOME/.local/lib"
	# Beside where it goes: the temporary folder of the system may not let programs run.
	work=$(mktemp -d "$HOME/.local/lib/astreo-get.XXXXXX")
	trap 'rm -rf "$work"; rmdir "$program" 2>/dev/null || :' EXIT
	trap 'exit 1' HUP INT TERM

	fetch "$releases/latest/download/latest.json" "$work/latest.json" 65536
	fetch "$releases/latest/download/latest.json.minisig" "$work/latest.json.minisig" 65536
	signed

	flat=$(tr -d ' \t\r\n' <"$work/latest.json")
	version=$(printf '%s' "$flat" | sed -n 's/.*"version":"\([0-9]*\.[0-9]*\.[0-9]*\)".*/\1/p')
	entry=$(printf '%s' "$flat" | sed -n "s/.*\"linux-$processor\":{\([^{}]*\)}.*/\1/p")
	name=$(printf '%s' "$entry" | sed -n 's/.*"name":"\([A-Za-z0-9_][A-Za-z0-9._-]*\)".*/\1/p')
	sum=$(printf '%s' "$entry" | sed -n 's/.*"sha256":"\([0-9a-f]*\)".*/\1/p')
	size=$(printf '%s' "$entry" | sed -n 's/.*"size":\([0-9]*\).*/\1/p')
	[ -n "$version" ] && [ -n "$name" ] && [ "${#sum}" = 64 ] && [ -n "$size" ] ||
		fail "That release has nothing for this computer." "Esa versión no trae nada para este equipo."

	# An Astreo that runs may be updating itself: one at a time, and then what there is counts.
	mkdir -p "$program"
	if command -v flock >/dev/null 2>&1; then
		exec 9<"$program"
		flock 9
	fi
	installed=
	if [ -x "$program/astreo" ]; then
		installed=$("$program/astreo" --version </dev/null 2>/dev/null) || installed=
	fi
	# Never back: an old release, signed as it is, could be a way to a known fault.
	newest=$(printf '%s\n%s\n' "$installed" "$version" | sort -V | tail -n 1)
	if [ -z "$installed" ] || { [ "$installed" != "$version" ] && [ "$newest" = "$version" ]; }; then
		put_in_place
	elif [ ! -f "$program/install.sh" ]; then
		put_in_place
	fi
	exec 9<&-

	walls
	keep_serving
}

say() {
	if [ -n "$spanish" ]; then
		printf '%s\n' "$2"
	else
		printf '%s\n' "$1"
	fi
}

fail() {
	say "$1" "$2" >&2
	exit 1
}

# The one command that needs sudo, for the package manager there is.
package() {
	if command -v apt-get >/dev/null 2>&1; then
		echo "  sudo apt-get install $*"
	elif command -v dnf >/dev/null 2>&1; then
		echo "  sudo dnf install $*"
	elif command -v pacman >/dev/null 2>&1; then
		echo "  sudo pacman -S $*"
	elif command -v zypper >/dev/null 2>&1; then
		echo "  sudo zypper install $*"
	else
		say "  (with your package manager) $*" "  (con tu gestor de paquetes) $*"
	fi
}

# fetch URL FILE LIMIT
fetch() {
	# Plain HTTP only to this same computer, which is how it is tried.
	case $1 in
		http://127.0.0.1:*) protocols='=http' ;;
		*) protocols='=https' ;;
	esac
	curl -q --fail --silent --location --retry 2 --proto "$protocols" --connect-timeout 20 \
		--speed-limit 1000 --speed-time 30 --max-filesize "$3" --output "$2" "$1" </dev/null ||
		fail "It could not be downloaded: $1" "No se ha podido descargar: $1"
}

# The signature of minisign, which is Ed25519 over the BLAKE2b of the file, checked with OpenSSL.
signed() {
	openssl pkeyutl -help 2>&1 | grep -q -e -rawin ||
		fail "This OpenSSL is too old to check the signature: version 3 is needed." \
			"Este OpenSSL es demasiado viejo para comprobar la firma: hace falta la versión 3."
	sed -n 2p "$work/latest.json.minisig" | openssl base64 -d -A >"$work/signature" 2>/dev/null || :
	{
		# What says of an Ed25519 key that it is one, before its 32 bytes.
		printf '\060\052\060\005\006\003\053\145\160\003\041\000'
		printf '%s' "$KEY" | openssl base64 -d -A | tail -c 32
	} >"$work/key"
	tail -c 64 "$work/signature" >"$work/ed25519"
	openssl dgst -blake2b512 -binary "$work/latest.json" >"$work/hash"
	if ! {
		[ "$(wc -c <"$work/signature" | tr -d ' ')" = 74 ] &&
			[ "$(head -c 2 "$work/signature")" = ED ] &&
			openssl pkeyutl -verify -pubin -inkey "$work/key" -keyform DER -rawin \
				-in "$work/hash" -sigfile "$work/ed25519" >/dev/null 2>&1
	}; then
		fail "What was downloaded is not signed with Astreo's key. Nothing was installed." \
			"Lo descargado no está firmado con la clave de Astreo. No se ha instalado nada."
	fi
}

put_in_place() {
	fetch "$releases/download/v$version/$name" "$work/$name" "$size"
	[ "$(wc -c <"$work/$name" | tr -d ' ')" = "$size" ] &&
		[ "$(sha256sum <"$work/$name" | cut -c 1-64)" = "$sum" ] ||
		fail "The download is not the file that was signed. Nothing was installed." \
			"La descarga no es el fichero que se firmó. No se ha instalado nada."
	tar -xzf "$work/$name" -C "$work"
	if ! "$work/astreo/astreo" --version </dev/null >/dev/null 2>"$work/why"; then
		say "Astreo can't run in this computer:" "Astreo no puede ejecutarse en este equipo:"
		head -n 5 "$work/why"
		say "If a library is missing, this installs what it uses:" \
			"Si falta una biblioteca, esto instala las que usa:"
		if command -v apt-get >/dev/null 2>&1; then
			package git libfontconfig1 libvulkan1 libwayland-client0 libx11-xcb1 libxcb1 \
				libxkbcommon0 libxkbcommon-x11-0
		else
			package git fontconfig vulkan-loader wayland libxcb libxkbcommon libxkbcommon-x11
		fi
		exit 1
	fi
	# Its words about bubblewrap are said below, in the person's language.
	sh "$work/astreo/install.sh" >/dev/null
}

# Without bubblewrap it still serves, and says that no agent starts.
walls() {
	if ! command -v bwrap >/dev/null 2>&1; then
		say "bubblewrap is missing, so no agent can start. This installs it:" \
			"Falta bubblewrap, así que ningún agente puede empezar. Esto lo instala:"
		package bubblewrap
	elif ! bwrap --unshare-all --ro-bind / / true </dev/null >/dev/null 2>&1; then
		say "Your system does not let bubblewrap work, so no agent can start. On Ubuntu, this allows it:" \
			"Tu sistema no deja funcionar a bubblewrap, así que ningún agente puede empezar. En Ubuntu, esto lo permite:"
		echo "  sudo install -m 644 \"$program/bwrap.apparmor\" /etc/apparmor.d/astreo-bwrap && sudo apparmor_parser --replace /etc/apparmor.d/astreo-bwrap"
	fi
}

keep_serving() {
	user=$(id -un)
	# A session over SSH or `su` may not say where the services of the person are.
	if [ -z "${XDG_RUNTIME_DIR:-}" ] && [ -d "/run/user/$(id -u)" ]; then
		XDG_RUNTIME_DIR=/run/user/$(id -u)
		export XDG_RUNTIME_DIR
	fi
	if ! command -v systemctl >/dev/null 2>&1 || ! systemctl --user show-environment >/dev/null 2>&1; then
		say "There is no systemd here to keep it running. Start it, and have it start with the computer, with:" \
			"Aquí no hay systemd que lo mantenga en marcha. Arráncalo, y haz que arranque con el equipo, con:"
		echo "  \"$program/astreo\" --serve"
		return 0
	fi
	"$program/astreo" --serve --set-up </dev/null
	systemctl --user daemon-reload
	# One that is running is left alone: it changes to a newer version when nothing is at work in it.
	systemctl --user start astreo.service
	if [ "$(loginctl show-user "$user" --property=Linger 2>/dev/null)" != Linger=yes ] &&
		! loginctl --no-ask-password enable-linger "$user" >/dev/null 2>&1; then
		say "So that it also runs while you are not signed in:" \
			"Para que funcione también sin tener la sesión abierta:"
		echo "  sudo loginctl enable-linger $user"
	fi
	"$program/astreo" --serve --add </dev/null
}

# In the last line, so that a download that is cut does nothing.
main "$@"
