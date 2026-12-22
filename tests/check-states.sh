#!/usr/bin/env bash
# Compares every block state, turned and mirrored, with Minecraft 26.3 itself.
# MINECRAFT_CLASSPATH can supply an absolute classpath for the client and its
# libraries instead of a Prism installation.
set -euo pipefail
cd "$(dirname "$0")/.."
project=$PWD
source tests/prism.sh
cp="${MINECRAFT_CLASSPATH:-$(find "$prism/libraries" -name '*.jar' | joined)}"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
(cd "$work" && "$java" -Djava.awt.headless=true -cp "$cp" "$project/tests/StateOracle.java" states.tsv)
cargo run --quiet --package strata-core --example dev -- states < "$work/states.tsv"
