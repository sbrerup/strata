#!/usr/bin/env bash
# Run in a separate JVM. No saves, Minecraft instances or mod settings are changed.
set -eu
cd "$(dirname "$0")/.."
project=$PWD
prism="${PRISM_HOME:-$HOME/.local/share/PrismLauncher}"
mods="${MINECRAFT_MODS:-$prism/instances/god-tier-26.3/minecraft/mods}"
java="${JAVA:-$prism/java/java-runtime-epsilon/bin/java}"
cp=$(find "$prism/libraries" -name '*.jar' | paste -sd:)
cd build
"$java" -Djava.awt.headless=true -cp "$cp:$mods/*" "$project/tests/Interop.java" mill cottage viaduct assist-castle assist-court assist-walk
for example in mill cottage viaduct assist-castle assist-court assist-walk; do
    QT_QPA_PLATFORMTHEME=none QT_QPA_PLATFORM=offscreen ./strata --test "$example.axiom.bp"
done

mkdir -p placement-fixtures
STRATA_INTENT_FIXTURES="$PWD/placement-fixtures" QT_QPA_PLATFORMTHEME=none QT_QPA_PLATFORM=offscreen ./strata --test
STRATA_INTENT_FIXTURES="$PWD/placement-fixtures" STRATA_SHOP_FIXTURES="$PWD" QT_QPA_PLATFORMTHEME=none QT_QPA_PLATFORM=offscreen ./strata --test-editor
"$java" -Djava.awt.headless=true -cp "$cp:$mods/*" "$project/tests/IntentPlacement.java" placement-fixtures "$project/trials"
"$java" -Djava.awt.headless=true -cp "$cp:$mods/*" "$project/tests/Shop.java" "$PWD"
