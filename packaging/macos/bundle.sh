#!/bin/bash
# Makes Astreo.app, its disk image and the archive it updates itself from, in target/dist.
#
#   packaging/macos/bundle.sh [aarch64-apple-darwin | x86_64-apple-darwin]
#
# Signs ad hoc unless ASTREO_SIGN_IDENTITY names a "Developer ID Application" identity that is
# already in a keychain. With that and APPLE_ID, APPLE_TEAM_ID and APPLE_APP_PASSWORD, it also
# notarizes.
#
# The hardened runtime is on and there are no entitlements, as none is needed: what Astreo starts
# (sandbox-exec, git, the agents, terminals) runs under its own signature, not ours; Astreo makes
# no code at run time and loads no library that is not the system's; the shaders are compiled by
# a service of macOS; and it uses no camera, microphone or Apple events.
set -euo pipefail
cd "$(dirname "$0")/../.."

target=${1:-$(rustc -vV | sed -n 's/^host: //p')}
case $target in
	aarch64-apple-darwin) arch=aarch64 ;;
	x86_64-apple-darwin) arch=x86_64 ;;
	*) echo "not a target of macOS: $target" >&2 && exit 2 ;;
esac
version=$(cargo pkgid -p astreo | sed 's/.*[#@]//')
built=${CARGO_TARGET_DIR:-target}
out=$built/dist
work=$built/package/$target
rm -rf "$work"
mkdir -p "$work" "$out"

python3 packaging/notices.py --target "$target" --out "$work/notices.txt"
ASTREO_NOTICES="$(cd "$work" && pwd)/notices.txt" MACOSX_DEPLOYMENT_TARGET=13.0 \
	cargo build --release --locked -p astreo --target "$target"

app=$work/Astreo.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/en.lproj" "$app/Contents/Resources/es.lproj"
cp "$built/$target/release/astreo" "$app/Contents/MacOS/astreo"
sed "s/@VERSION@/$version/g" packaging/macos/Info.plist.in >"$app/Contents/Info.plist"
cp LICENSE "$app/Contents/Resources/LICENSE"
cp "$work/notices.txt" "$app/Contents/Resources/notices.txt"
# The folders say which languages there are, so that what macOS adds to menus is in them.
usage="Tus proyectos de ahí, y los agentes que pones a trabajar en ellos, lo necesitan."
for folder in Desktop Documents Downloads RemovableVolumes NetworkVolumes; do
	case $folder in
		*Volumes) key=NS${folder}UsageDescription ;;
		*) key=NS${folder}FolderUsageDescription ;;
	esac
	echo "\"$key\" = \"$usage\";"
done >"$app/Contents/Resources/es.lproj/InfoPlist.strings"

icons=$work/Astreo.iconset
mkdir "$icons"
for size in 16 32 128 256 512; do
	cp "packaging/icons/macos/$size.png" "$icons/icon_${size}x$size.png"
	cp "packaging/icons/macos/$((size * 2)).png" "$icons/icon_${size}x$size@2x.png"
done
iconutil -c icns -o "$app/Contents/Resources/Astreo.icns" "$icons"

identity=${ASTREO_SIGN_IDENTITY:--}
sign=(codesign --force --sign "$identity")
[[ $identity == - ]] || sign+=(--timestamp)
"${sign[@]}" --options runtime "$app"
codesign --verify --strict "$app"

notarize=
if [[ $identity != - && -n ${APPLE_ID:-} && -n ${APPLE_TEAM_ID:-} && -n ${APPLE_APP_PASSWORD:-} ]]; then
	notarize=yes
fi
# Sends a file to Apple and waits for it to accept it.
submit() {
	xcrun notarytool submit "$1" --wait --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" \
		--password "$APPLE_APP_PASSWORD"
}
if [[ $notarize ]]; then
	ditto -c -k --keepParent "$app" "$work/notarize.zip"
	submit "$work/notarize.zip"
	xcrun stapler staple "$app"
fi

dmg=$out/Astreo-$version-macos-$arch.dmg
mkdir "$work/dmg"
ditto "$app" "$work/dmg/Astreo.app"
ln -s /Applications "$work/dmg/Applications"
hdiutil create -quiet -ov -volname Astreo -srcfolder "$work/dmg" -format UDZO "$dmg"
if [[ $identity != - ]]; then
	"${sign[@]}" "$dmg"
fi
if [[ $notarize ]]; then
	submit "$dmg"
	xcrun stapler staple "$dmg"
fi

# Without COPYFILE_DISABLE, tar adds files of its own that would break the signature.
COPYFILE_DISABLE=1 tar -czf "$out/Astreo-$version-macos-$arch.app.tar.gz" -C "$work" Astreo.app
echo "$dmg"
