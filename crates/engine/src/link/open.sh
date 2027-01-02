#!/bin/sh
# Opens Astreo in this computer, for it to work with the projects of another. It does nothing else.
main() {
	case "$1" in
		[0-9][0-9][0-9]-[0-9][0-9][0-9]) ;;
		*)
			printf '%s\n' @NO_CODE@ >&2
			return 1
			;;
	esac
	# It is given on as it came, and is only letters and digits.
	case "$2" in
		'' | *[!0-9a-f]*)
			printf '%s\n' @NO_CODE@ >&2
			return 1
			;;
	esac
	to=astreo://@ADDRESS@/$1/@KEY@/$2
	# Its installed app first, then the program.
	if command -v open >/dev/null && open -b io.github.ross-cripto.astreo "$to" 2>/dev/null; then
		return 0
	fi
	if command -v astreo >/dev/null; then
		# It goes on after this terminal is closed, and keeps nothing of it.
		(astreo "$to" </dev/null &)
		return 0
	fi
	# A Mac downloads the app; a Linux has the line that installs it.
	case $(uname -s 2>/dev/null) in
		Linux) get=@LINE@ ;;
		*) get=@GET@ ;;
	esac
	printf '%s\n%s\n' @MISSING@ "$get" >&2
	return 1
}
# At the end, so that half of it does nothing.
main "$1" "$2"
