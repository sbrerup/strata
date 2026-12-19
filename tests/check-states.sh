#!/usr/bin/env bash
# Optional Java 26.3 oracle test. MINECRAFT_CLASSPATH can supply an absolute
# classpath for the client and its libraries instead of a Prism installation.
set -euo pipefail
cd "$(dirname "$0")/.."
project=$PWD
prism="${PRISM_HOME:-$HOME/.local/share/PrismLauncher}"
java="${JAVA:-$prism/java/java-runtime-epsilon/bin/java}"
cp="${MINECRAFT_CLASSPATH:-$(find "$prism/libraries" -name '*.jar' | paste -sd:)}"
rcc="${RCC:-$(pkg-config --variable=libexecdir Qt6Core)/rcc}"

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cd "$work"
"$java" -Djava.awt.headless=true -cp "$cp" "$project/tests/StateOracle.java" states.tsv

# Compile the production transform code against the bundled registry.
cp "$project/src/registry.json" .
echo '<RCC><qresource prefix="/src"><file>registry.json</file></qresource></RCC>' > registry.qrc
"$rcc" registry.qrc -o registry.cpp
"${CXX:-c++}" -std=c++20 -ffunction-sections -fdata-sections -Wl,--gc-sections -fPIC -include QImage -I"$project/src" \
    "$project/tests/oracle.cpp" "$project/src/world.cpp" registry.cpp \
    $(pkg-config --cflags --libs Qt6Gui) -o oracle
./oracle < states.tsv
