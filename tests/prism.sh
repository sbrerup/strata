# Shared by the optional Java checks. On Windows, run those from Git Bash.
if [[ "${OS:-}" == Windows_NT ]]; then
    prism="${PRISM_HOME:-$(cygpath -u "$APPDATA")/PrismLauncher}"
    # Java expects Windows paths and separators.
    joined() { cygpath -m -f - | paste -sd';'; }
    native() { cygpath -m "$1"; }
else
    prism="${PRISM_HOME:-$HOME/.local/share/PrismLauncher}"
    joined() { paste -sd:; }
    native() { echo "$1"; }
fi
java="${JAVA:-$prism/java/java-runtime-epsilon/bin/java}"
