#!/usr/bin/env bash
# Lance Varium.app dans un simulateur d'iPad et prend des captures d'écran
# (portrait puis paysage) ; échoue si l'app ne démarre pas ou plante.
#
#   packaging/ios/simulateur.sh dist/ios/Varium.app captures/
#
# Le simulateur est créé pour l'occasion (iPad Pro, sinon iPad Air, sinon un
# autre iPad, avec le runtime iOS le plus récent) puis supprimé. L'orientation
# est demandée à l'app par la variable VARIUM_ORIENTATION (src/ios/ecran.rs),
# simctl ne sachant pas tourner l'appareil.
set -euo pipefail

app="${1:?chemin de Varium.app}"
captures="${2:-captures}"
bundle=io.github.maxlestage.varium
mkdir -p "$captures"
captures="$(cd "$captures" && pwd)"

# Délai maximal pour une commande (macOS n'a pas `timeout`).
delai() {
  local s=$1
  shift
  perl -e 'alarm shift; exec @ARGV' "$s" "$@"
}

json=$(xcrun simctl list -j devicetypes runtimes)
read -r type runtime < <(python3 -c '
import json, sys
d = json.loads(sys.argv[1])
runtimes = [r for r in d["runtimes"] if r.get("isAvailable") and r.get("platform", r["name"]).startswith("iOS")]
runtimes.sort(key=lambda r: [int(x) for x in r["version"].split(".")])
if not runtimes:
    sys.exit("aucun runtime iOS disponible")
rt = runtimes[-1]
pris = {t["identifier"] for t in rt.get("supportedDeviceTypes", [])} or None
ipads = [t for t in d["devicetypes"] if t.get("productFamily") == "iPad" and (pris is None or t["identifier"] in pris)]
def rang(t):
    n = t["name"]
    return (0 if "iPad Pro" in n and "13" in n else 1 if "iPad Pro" in n else 2 if "iPad Air" in n else 3, n)
ipads.sort(key=rang)
if not ipads:
    sys.exit("aucun iPad pour " + rt["name"])
print(ipads[0]["identifier"], rt["identifier"])
' "$json")
echo "Simulateur : $type, $runtime"

udid=$(xcrun simctl create "Varium CI" "$type" "$runtime")
nettoyer() {
  xcrun simctl shutdown "$udid" >/dev/null 2>&1 || true
  xcrun simctl delete "$udid" >/dev/null 2>&1 || true
}
trap nettoyer EXIT

# Démarrage, avec deux nouvelles tentatives (le premier démarrage d'un runtime
# sur une machine neuve est parfois très lent).
demarre=
for essai in 1 2 3; do
  xcrun simctl boot "$udid" 2>/dev/null || true
  if delai 420 xcrun simctl bootstatus "$udid" -b; then
    demarre=1
    break
  fi
  echo "::warning::démarrage du simulateur, essai $essai échoué"
  xcrun simctl shutdown "$udid" 2>/dev/null || true
  sleep 10
done
[ -n "$demarre" ] || { echo "::error::le simulateur ne démarre pas"; exit 1; }

delai 300 xcrun simctl install "$udid" "$app"

# En marche ? (`launchctl list` dans le simulateur : PID de l'app).
en_marche() {
  xcrun simctl spawn "$udid" launchctl list 2>/dev/null |
    awk -v b="UIKitApplication:$bundle" 'index($3, b) == 1 && $1 != "-" { ok = 1 } END { exit !ok }'
}

lancer() {
  local orientation=$1
  xcrun simctl terminate "$udid" "$bundle" >/dev/null 2>&1 || true
  SIMCTL_CHILD_VARIUM_ORIENTATION="$orientation" \
    SIMCTL_CHILD_RUST_BACKTRACE=1 \
    SIMCTL_CHILD_RUST_LOG=info \
    delai 120 xcrun simctl launch \
    --stdout="$captures/varium-$orientation.log" \
    --stderr="$captures/varium-$orientation.log" \
    "$udid" "$bundle"
  # Premier lancement : compilation des shaders Metal, polices…
  sleep 25
  if ! en_marche; then
    echo "::error::Varium s'est arrêté ($orientation) ; journal :"
    tail -n 80 "$captures/varium-$orientation.log" || true
    return 1
  fi
  delai 60 xcrun simctl io "$udid" screenshot --type=png "$captures/ipad-$orientation.png"
  echo "Capture : $captures/ipad-$orientation.png"
}

statut=0
lancer portrait || statut=1
lancer paysage || statut=1

# Rapports de plantage éventuels.
find "$HOME/Library/Logs/DiagnosticReports" -name 'varium*' -mmin -30 \
  -exec cp {} "$captures/" \; 2>/dev/null || true
exit $statut
