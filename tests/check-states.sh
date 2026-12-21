#!/usr/bin/env bash
# Optional Java 26.3 oracle test. MINECRAFT_CLASSPATH can supply an absolute
# classpath for the client and its libraries instead of a Prism installation.
set -euo pipefail
cd "$(dirname "$0")/.."
project=$PWD
source tests/prism.sh
cp="${MINECRAFT_CLASSPATH:-$(find "$prism/libraries" -name '*.jar' | joined)}"

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cd "$work"
"$java" -Djava.awt.headless=true -cp "$cp" "$project/tests/StateOracle.java" states.tsv

# The built program checks its own transforms and bundled registry.
QT_QPA_PLATFORMTHEME=none QT_QPA_PLATFORM=offscreen "$project/build/strata" --test-states < states.tsv
