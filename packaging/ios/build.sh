#!/usr/bin/env bash
# Construit Varium.app pour iPadOS (à lancer sur un Mac avec Xcode).
#
#   packaging/ios/build.sh simulateur   # dist/ios/Varium.app (simulateur Apple Silicon)
#                                       # + dist/ios/varium-ios-simulateur.zip
#   packaging/ios/build.sh appareil     # dist/ios/Varium.app signée + dist/ios/Varium.ipa
#
# Variables :
#   VARIUM_BUILD                   numéro de build (CFBundleVersion), 1 par défaut ;
#                                  GitHub Actions passe le numéro de l'exécution
#   IOS_SIGN_IDENTITY              (appareil) identité de signature, ex. « Apple
#                                  Distribution: Nom (TEAMID) » ou son empreinte SHA-1
#   IOS_PROVISIONING_PROFILE_PATH  (appareil) chemin du profil .mobileprovision
#   VARIUM_PROFIL_CARGO            release (défaut) ou dev
#
# Sans Xcode project : cargo construit l'exécutable, le script assemble le paquet
# (Info.plist, icône compilée par actool, profil, signature) et l'IPA
# (Payload/Varium.app zippé), comme le ferait `xcodebuild -exportArchive`.
set -euo pipefail

mode="${1:-simulateur}"
racine="$(cd "$(dirname "$0")/../.." && pwd)"
ici="$racine/packaging/ios"
sortie="$racine/dist/ios"
profil_cargo="${VARIUM_PROFIL_CARGO:-release}"
build="${VARIUM_BUILD:-1}"
export IPHONEOS_DEPLOYMENT_TARGET="16.0"

case "$mode" in
  simulateur)
    cible=aarch64-apple-ios-sim
    sdk=iphonesimulator
    plateforme=iPhoneSimulator
    ;;
  appareil)
    cible=aarch64-apple-ios
    sdk=iphoneos
    plateforme=iPhoneOS
    : "${IOS_SIGN_IDENTITY:?IOS_SIGN_IDENTITY manquant (identité « Apple Distribution »)}"
    : "${IOS_PROVISIONING_PROFILE_PATH:?IOS_PROVISIONING_PROFILE_PATH manquant (profil .mobileprovision)}"
    ;;
  *)
    echo "usage : $0 simulateur|appareil" >&2
    exit 2
    ;;
esac

version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$racine/Cargo.toml" | head -1)
echo "Varium $version ($build) pour $sdk"

# --- Exécutable ---------------------------------------------------------------
SDKROOT="$(xcrun --sdk "$sdk" --show-sdk-path)"
export SDKROOT
rustup target add "$cible" >/dev/null
if [ "$profil_cargo" = release ]; then
  (cd "$racine" && cargo build --release --locked -p varium --target "$cible")
  binaire="$racine/target/$cible/release/varium"
else
  (cd "$racine" && cargo build --locked -p varium --target "$cible")
  binaire="$racine/target/$cible/debug/varium"
fi

# --- Paquet Varium.app ----------------------------------------------------------
app="$sortie/Varium.app"
rm -rf "$sortie"
mkdir -p "$app"
cp "$binaire" "$app/varium"
cp "$racine/crates/varium/assets/fonts/LICENSE-OFL.txt" "$app/"

plist="$app/Info.plist"
sed -e "s/@VERSION@/$version/g" -e "s/@BUILD@/$build/g" "$ici/Info.plist" > "$plist"
pb() { /usr/libexec/PlistBuddy -c "$1" "$plist"; }

# Clés du SDK et de Xcode (App Store Connect les vérifie, comme pour un projet Xcode).
sdk_version=$(xcrun --sdk "$sdk" --show-sdk-version)
sdk_build=$(xcrun --sdk "$sdk" --show-sdk-build-version)
xcode_version=$(xcodebuild -version | awk '/^Xcode/ {print $2}')
xcode_build=$(xcodebuild -version | awk '/Build version/ {print $3}')
IFS=. read -r xa xb xc <<<"$xcode_version"
dtxcode=$(printf "%02d%d%d" "${xa:-0}" "${xb:-0}" "${xc:-0}")
pb "Add :CFBundleSupportedPlatforms array"
pb "Add :CFBundleSupportedPlatforms:0 string $plateforme"
pb "Add :DTPlatformName string $sdk"
pb "Add :DTPlatformVersion string $sdk_version"
pb "Add :DTPlatformBuild string $sdk_build"
pb "Add :DTSDKName string $sdk$sdk_version"
pb "Add :DTSDKBuild string $sdk_build"
pb "Add :DTXcode string $dtxcode"
pb "Add :DTXcodeBuild string $xcode_build"
pb "Add :DTCompiler string com.apple.compilers.llvm.clang.1_0"
pb "Add :BuildMachineOSBuild string $(sw_vers -buildVersion)"

# Icône : catalogue d'actifs compilé (Assets.car + icônes de l'écran d'accueil).
partiel="$(mktemp -d)/partiel.plist"
xcrun actool "$ici/Assets.xcassets" \
  --compile "$app" \
  --platform "$sdk" \
  --minimum-deployment-target "$IPHONEOS_DEPLOYMENT_TARGET" \
  --target-device ipad \
  --app-icon AppIcon \
  --output-partial-info-plist "$partiel" \
  --output-format human-readable-text --notices --warnings
/usr/libexec/PlistBuddy -c "Delete :CFBundleIconName" "$partiel" 2>/dev/null || true
pb "Merge $partiel"

plutil -lint "$plist"
plutil -convert binary1 "$plist"

# Ce qui a servi à l'édition de liens (App Store Connect refuse un SDK trop ancien).
otool -l "$app/varium" | grep -A5 LC_BUILD_VERSION || true

# --- Signature -----------------------------------------------------------------
if [ "$mode" = simulateur ]; then
  codesign --force --sign - --timestamp=none "$app"
  (cd "$sortie" && ditto -c -k --keepParent Varium.app varium-ios-simulateur.zip)
  echo "Prêt : $app et $sortie/varium-ios-simulateur.zip"
  exit 0
fi

cp "$IOS_PROVISIONING_PROFILE_PATH" "$app/embedded.mobileprovision"
# Droits : ceux du profil (identifiant d'app, équipe, TestFlight), d'après le
# modèle Varium.entitlements.
profil_plist="$(mktemp -d)/profil.plist"
security cms -D -i "$IOS_PROVISIONING_PROFILE_PATH" > "$profil_plist"
lire() { /usr/libexec/PlistBuddy -c "Print :$1" "$profil_plist"; }
equipe=$(lire "Entitlements:com.apple.developer.team-identifier")
app_id=$(lire "Entitlements:application-identifier")
if [ "$app_id" != "$equipe.io.github.maxlestage.varium" ]; then
  echo "Le profil est pour « $app_id », pas pour $equipe.io.github.maxlestage.varium" >&2
  exit 1
fi
beta=$(lire "Entitlements:beta-reports-active" 2>/dev/null || echo false)
debogage=$(lire "Entitlements:get-task-allow" 2>/dev/null || echo false)
droits="$(mktemp -d)/Varium.entitlements"
sed -e "s/@TEAM_ID@/$equipe/g" -e "s/@BETA_REPORTS@/$beta/g" "$ici/Varium.entitlements" > "$droits"
# Profil de développement (iPad de test) : débogage permis, pas de TestFlight.
/usr/libexec/PlistBuddy -c "Set :get-task-allow $debogage" "$droits"
if [ "$beta" != true ]; then
  /usr/libexec/PlistBuddy -c "Delete :beta-reports-active" "$droits"
fi
plutil -lint "$droits"

codesign --force --sign "$IOS_SIGN_IDENTITY" --entitlements "$droits" \
  --generate-entitlement-der --timestamp=none "$app"
codesign --verify --strict --verbose=2 "$app"

# --- IPA -------------------------------------------------------------------------
paquet="$(mktemp -d)"
mkdir -p "$paquet/Payload"
cp -R "$app" "$paquet/Payload/"
(cd "$paquet" && zip -qry "$sortie/Varium.ipa" Payload)
echo "Prêt : $sortie/Varium.ipa"
