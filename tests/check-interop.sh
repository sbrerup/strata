#!/usr/bin/env bash
# Run in a separate JVM. No saves, Minecraft instances or mod settings are changed.
# Uses the first Prism instance with Litematica. Set MINECRAFT_MODS for another.
set -eu
cd "$(dirname "$0")/.."
project=$PWD
source tests/prism.sh
mods="${MINECRAFT_MODS:-$(find "$prism/instances" -ipath '*minecraft/mods/litematica*.jar' -exec dirname {} \; | head -1)}"
if [[ -z "$mods" ]]; then
    echo "Install Litematica, MaLiLib and Axiom for Minecraft 26.3 in a Prism instance first." >&2
    exit 1
fi
cp=$({ find "$prism/libraries" -name '*.jar'; echo "$mods/*"; } | joined)
cd build
"$java" -Djava.awt.headless=true -cp "$cp" "$project/tests/Interop.java" mill cottage viaduct assist-castle assist-court assist-walk
for example in mill cottage viaduct assist-castle assist-court assist-walk; do
    QT_QPA_PLATFORMTHEME=none QT_QPA_PLATFORM=offscreen ./strata --test "$example.axiom.bp"
done

mkdir -p placement-fixtures
STRATA_INTENT_FIXTURES="$PWD/placement-fixtures" QT_QPA_PLATFORMTHEME=none QT_QPA_PLATFORM=offscreen ./strata --test
STRATA_INTENT_FIXTURES="$PWD/placement-fixtures" STRATA_SHOP_FIXTURES="$PWD" QT_QPA_PLATFORMTHEME=none QT_QPA_PLATFORM=offscreen ./strata --test-editor
"$java" -Djava.awt.headless=true -cp "$cp" "$project/tests/IntentPlacement.java" placement-fixtures "$project/trials"
"$java" -Djava.awt.headless=true -cp "$cp" "$project/tests/Shop.java" "$PWD"
