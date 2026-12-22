#!/usr/bin/env bash
# Gives exported builds to the real Litematica and Axiom. Runs in a separate JVM: no saves,
# Minecraft instances or mod settings are changed.
# Uses the first Prism instance with Litematica. Set MINECRAFT_MODS for another.
set -euo pipefail
cd "$(dirname "$0")/.."
project=$PWD
source tests/prism.sh
mods="${MINECRAFT_MODS:-$(find "$prism/instances" -ipath '*minecraft/mods/litematica*.jar' -exec dirname {} \; | head -1)}"
if [[ -z "$mods" ]]; then
    echo "Install Litematica, MaLiLib and Axiom for Minecraft 26.3 in a Prism instance first." >&2
    exit 1
fi
cp=$({ find "$prism/libraries" -name '*.jar'; echo "$mods/*"; } | joined)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
files=$(native "$work")

builds=("Briarwind Mill" "Gabled Cottage" "Suncrest Viaduct" "Assist Castle" "Four Lanterns Court" "Lantern Walk")
sources=("${builds[@]/#/examples/}")
returned=("${builds[@]/#/$files/}")
cargo build --quiet --package strata-core --example dev
dev() { cargo run --quiet --package strata-core --example dev -- "$@"; }
dev export "$files" "${sources[@]/%/.strata}"
STRATA_FIXTURES="$files" cargo test --quiet --package strata-core --test format \
    --package strata-plan --test delivery --test reconcile --package strata-details --test rooms

java() { "$java" -Djava.awt.headless=true -cp "$cp" "$@"; }
(cd "$work" && java "$project/tests/Interop.java" "${builds[@]}")
# What Axiom wrote itself.
dev check "${returned[@]/%/.axiom.bp}"
java "$project/tests/IntentPlacement.java" "$files" "$project/trials"
java "$project/tests/Shop.java" "$files"
