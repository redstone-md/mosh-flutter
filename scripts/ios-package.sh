#!/usr/bin/env bash
# Archives the iOS app. With the App Store Connect key it exports the archive
# signed for the App Store and, with MOSH_IOS_UPLOAD=true, uploads it to
# TestFlight. Without the key (forks) only the unsigned archive is made:
# proof that the app still builds.
#
#   bash scripts/ios-package.sh
#
# Run after `flutter build ios --config-only`, which writes the build name,
# number and dart defines that the Xcode build reads. The archive is never
# signed: automatic signing there wants a development profile, which needs a
# registered device. The export signs it for distribution instead, with the
# Apple Distribution identity that scripts/apple-import-identity.sh put in
# the keychain (MOSH_SIGN_IDENTITY) and the App Store profile that
# scripts/ios-profile.mjs fetches or creates with the key, so the repo holds
# no profile (CODE_SIGNING.md).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BUNDLE_ID=app.mosh.mosh # PRODUCT_BUNDLE_IDENTIFIER of the Runner target
EXTENSION_ID="$BUNDLE_ID.NotificationService" # and of the NotificationService target
ARCHIVE="$ROOT/build/ios/Mosh.xcarchive"
DIST="$ROOT/build/ios-dist"
XCODE=(-workspace "$ROOT/ios/Runner.xcworkspace" -scheme Runner -configuration Release
  -destination generic/platform=iOS -archivePath "$ARCHIVE" -quiet
  # Fixed paths so CI can cache the Rust builds and the Swift packages.
  -derivedDataPath "$ROOT/build/ios/DerivedData" -clonedSourcePackagesDirPath "$ROOT/build/ios/SourcePackages")

fail() {
  echo "error: $*" >&2
  exit 1
}

# The embed build phase prints nothing under -quiet, so check its result:
# without Moss the app starts but never reaches the network, without the
# call engine every call ends asking to update Mosh. grep reads all of nm's
# output: `grep -q` would quit at the match, and nm's SIGPIPE would fail the
# pipeline under pipefail.
check_frameworks() {
  local frameworks="$ARCHIVE/Products/Applications/Runner.app/Frameworks"
  nm -gU "$frameworks/Moss.framework/Moss" | grep ' _Moss_Init$' >/dev/null ||
    fail "the app has no Moss.framework exporting Moss_Init"
  nm -gU "$frameworks/MoshSnowflake.framework/MoshSnowflake" | grep ' _MoshSnowflake_Start$' >/dev/null ||
    fail "the app has no MoshSnowflake.framework exporting MoshSnowflake_Start"
  nm -gU "$frameworks/MoshMedia.framework/MoshMedia" | grep ' _mosh_media_protocol$' >/dev/null ||
    fail "the app has no MoshMedia.framework exporting mosh_media_protocol"
  # Without it a closed iPhone shows "New message" for every text.
  [ -x "$ARCHIVE/Products/Applications/Runner.app/PlugIns/NotificationService.appex/NotificationService" ] ||
    fail "the app has no notification extension"
}

xcodebuild "${XCODE[@]}" CODE_SIGNING_ALLOWED=NO archive
check_frameworks

if [ -z "${APP_STORE_CONNECT_KEY_P8_BASE64:-}" ]; then
  [ "${MOSH_IOS_UPLOAD:-false}" != true ] || fail "an upload to TestFlight needs the App Store Connect key"
  echo "no App Store Connect key; the archive stays unsigned"
  exit 0
fi
[ -n "${APP_STORE_CONNECT_ISSUER_ID:-}" ] || fail "APP_STORE_CONNECT_ISSUER_ID is empty"
[ -n "${APP_STORE_CONNECT_KEY_ID:-}" ] || fail "APP_STORE_CONNECT_KEY_ID is empty"
[ -n "${APPLE_TEAM_ID:-}" ] || fail "APPLE_TEAM_ID is empty"
[ -n "${MOSH_SIGN_IDENTITY:-}" ] && [ -n "${MOSH_SIGN_CERT_SERIAL:-}" ] ||
  fail "no Apple Distribution identity was imported"

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
KEY="$WORK/AuthKey_$APP_STORE_CONNECT_KEY_ID.p8"
printf '%s' "$APP_STORE_CONNECT_KEY_P8_BASE64" | base64 --decode > "$KEY"
AUTH=(-authenticationKeyPath "$KEY" -authenticationKeyID "$APP_STORE_CONNECT_KEY_ID"
  -authenticationKeyIssuerID "$APP_STORE_CONNECT_ISSUER_ID")
PROFILE="$(node "$ROOT/scripts/ios-profile.mjs" "$KEY" "$BUNDLE_ID" "$MOSH_SIGN_CERT_SERIAL")"
EXTENSION_PROFILE="$(node "$ROOT/scripts/ios-profile.mjs" "$KEY" "$EXTENSION_ID" "$MOSH_SIGN_CERT_SERIAL" --extension)"
echo "provisioning profiles: $PROFILE, $EXTENSION_PROFILE"

# The archive is unsigned, and the export keeps only the entitlements it
# reads from the archived app's signature, so the app is signed ad hoc with
# them first, nested code before it. Push lets a call ring a closed iPhone
# through PushKit (MOSH-111); the shared Keychain group carries the preview
# keys from the app to its notification extension (MOSH-112).
APP="$ARCHIVE/Products/Applications/Runner.app"
EXTENSION="$APP/PlugIns/NotificationService.appex"
entitlements() {
  cat <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
$1	<key>keychain-access-groups</key>
	<array>
		<string>$APPLE_TEAM_ID.$BUNDLE_ID.shared</string>
	</array>
</dict>
</plist>
PLIST
}
entitlements $'\t<key>aps-environment</key>\n\t<string>production</string>\n' > "$WORK/app.plist"
entitlements "" > "$WORK/extension.plist"
codesign --force --deep --sign - "$APP"
codesign --force --sign - --entitlements "$WORK/extension.plist" "$EXTENSION"
codesign --force --sign - --entitlements "$WORK/app.plist" "$APP"

export_archive() {
  cat > "$WORK/ExportOptions.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>method</key>
	<string>app-store-connect</string>
	<key>destination</key>
	<string>$1</string>
	<key>teamID</key>
	<string>$APPLE_TEAM_ID</string>
	<key>signingStyle</key>
	<string>manual</string>
	<key>signingCertificate</key>
	<string>$MOSH_SIGN_IDENTITY</string>
	<key>provisioningProfiles</key>
	<dict>
		<key>$BUNDLE_ID</key>
		<string>$PROFILE</string>
		<key>$EXTENSION_ID</key>
		<string>$EXTENSION_PROFILE</string>
	</dict>
	<key>manageAppVersionAndBuildNumber</key>
	<false/>
	<key>uploadSymbols</key>
	<true/>
</dict>
</plist>
PLIST
  xcodebuild -exportArchive -archivePath "$ARCHIVE" -exportPath "$DIST" \
    -exportOptionsPlist "$WORK/ExportOptions.plist" "${AUTH[@]}"
}

# An app signed without push gets no tokens, and no call reaches it closed,
# so the signed app is checked before anything is uploaded; the upload is a
# second export of the same archive with the same signing.
export_archive export
unzip -q -o "$DIST"/*.ipa -d "$WORK/ipa"
entitlements="$(codesign -d --entitlements - --xml "$WORK/ipa/Payload/Runner.app" 2>/dev/null || true)"
grep -q aps-environment <<<"$entitlements" ||
  fail "the exported app has no push entitlement: $entitlements"
extension="$(codesign -d --entitlements - --xml "$WORK/ipa/Payload/Runner.app/PlugIns/NotificationService.appex" 2>/dev/null || true)"
grep -q "$BUNDLE_ID.shared" <<<"$extension" ||
  fail "the exported notification extension cannot read the app's Keychain group: $extension"
if [ "${MOSH_IOS_UPLOAD:-false}" = true ]; then
  export_archive upload
  echo "uploaded to TestFlight"
else
  echo "exported to $DIST"
fi
