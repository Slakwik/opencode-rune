#!/usr/bin/env bash
# vcode-sign-macos.sh <unsigned app zip> <out dir> <arch>: signs "vcode.app"
# inside-out (each Contents/Frameworks/*.dylib, then the app) with Anomaly's Developer ID identity
# (hardened runtime, secure timestamp, microphone entitlement on the app), notarizes and staples
# it, then writes:
#   vcode-<version>-macos-<arch>.tar.zst  (root "vcode.app", preferred auto-updater archive)
#   vcode-<version>-macos-<arch>.zip      (root "vcode.app", legacy auto-updater fallback)
#   vcode-<version>-macos-<arch>.dmg      (signed, notarized, stapled, with /Applications link)
#
# Optional overrides for side-by-side PR builds:
#   VCODE_APP_NAME    (default: "vcode")
#   VCODE_BUNDLE_ID   (default: "ru.itbg.velis.vcode")
#   VCODE_FILE_STEM   (default: "vcode-$VCODE_VERSION")
. "$(dirname "$0")/lib.sh"

input=$1
out=$2
release=$(cd "$(dirname "$0")" && pwd)
app_name=${VCODE_APP_NAME:-vcode}
bundle_id=${VCODE_BUNDLE_ID:-ru.itbg.velis.vcode}
stem=${VCODE_FILE_STEM:-vcode-$VCODE_VERSION}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"
arch=${3:-arm64}
zip="$out/$stem-macos-$arch.zip"
tar_zst="$out/$stem-macos-$arch.tar.zst"
dmg="$out/$stem-macos-$arch.dmg"
command -v zstd > /dev/null || die "zstd is required to create $tar_zst."

/usr/bin/ditto -x -k "$input" "$work/unpacked"
app="$work/unpacked/$app_name.app"
if [ ! -d "$app" ] || [ "$(find "$work/unpacked" -mindepth 1 -maxdepth 1 | wc -l | tr -d ' ')" != 1 ]; then
  die "The macOS build archive must hold exactly $app_name.app."
fi
[ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Contents/Info.plist")" = "$bundle_id" ] ||
  die "$app_name.app has the wrong bundle identifier."
[ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")" = "$VCODE_VERSION" ] ||
  die "$app_name.app is not version $VCODE_VERSION."

# The bundle's code: the app's executable, plus any dylibs directly in Contents/Frameworks (the
# executable split into libraries). Anything else that is Mach-O fails the release.
found=$(cd "$app" && find . -type f -exec sh -c 'file -b "$1" | grep -q Mach-O && printf "%s\n" "${1#./}"' _ {} \; | LC_ALL=C sort)
grep -Fxq Contents/MacOS/vcode-desktop <<< "$found" || die "$app_name.app has no Contents/MacOS/vcode-desktop."
dylibs=()
bundled_cli=""
unexpected=""
while IFS= read -r path; do
  case "$path" in
    Contents/MacOS/vcode-desktop) ;;
    Contents/Resources/opencode-cli) bundled_cli="$path" ;;
    Contents/Frameworks/*.dylib)
      if [ "${path#Contents/Frameworks/}" = "${path##*/}" ]; then dylibs+=("$path"); else unexpected+=" $path"; fi
      ;;
    *) unexpected+=" $path" ;;
  esac
done <<< "$found"
[ -z "$unexpected" ] || die "Unexpected Mach-O code in $app_name.app:$unexpected"

sign() {
  codesign --force --timestamp --options runtime --keychain "$SEER_KEYCHAIN" --sign "$SEER_SIGNING_IDENTITY" "$@"
}
notarize() {
  xcrun notarytool submit "$1" --key "$SEER_NOTARY_KEY" --key-id "$SEER_NOTARY_KEY_ID" --issuer "$SEER_NOTARY_ISSUER" --wait --timeout 45m
}

# Inside out: every dylib first (no entitlements: they belong to the app), then the bundled Bun CLI
# (matching official desktop-cli.plist: allow-jit + disable-library-validation for bun-pty), then
# the app.
for lib in ${dylibs[@]+"${dylibs[@]}"}; do
  sign "$app/$lib"
done
if [ -n "$bundled_cli" ]; then
  sign --entitlements "$release/vcode-cli.entitlements" "$app/$bundled_cli"
fi
sign --entitlements "$release/vcode.entitlements" "$app"
codesign --verify --deep --strict --verbose=2 "$app"

/usr/bin/ditto -c -k --sequesterRsrc --keepParent "$app" "$work/notarize.zip"
notarize "$work/notarize.zip"
xcrun stapler staple "$app"
xcrun stapler validate "$app"

rm -f "$zip" "$tar_zst" "$dmg"
/usr/bin/ditto -c -k --sequesterRsrc --keepParent "$app" "$zip"
# Strip macOS extended attributes / AppleDouble ._ files so codesign --verify --deep --strict
# and xcrun stapler validate stay identical across .tar.zst, .zip, and .dmg.
COPYFILE_DISABLE=1 /usr/bin/tar --format paxr --no-xattrs --no-mac-metadata -C "$work/unpacked" -cf - "$app_name.app" | zstd -T0 -19 -q -o "$tar_zst"

mkdir "$work/staging"
/usr/bin/ditto "$app" "$work/staging/$app_name.app"
ln -s /Applications "$work/staging/Applications"
hdiutil create -quiet -fs APFS -format ULFO -volname "$app_name" -srcfolder "$work/staging" "$dmg"
codesign --force --timestamp --keychain "$SEER_KEYCHAIN" --sign "$SEER_SIGNING_IDENTITY" "$dmg"
notarize "$dmg"
xcrun stapler staple "$dmg"
xcrun stapler validate "$dmg"
ls -l "$out"
