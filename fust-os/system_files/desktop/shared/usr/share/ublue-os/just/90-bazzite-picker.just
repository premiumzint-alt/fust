# vim: set ft=make :

# Interactive picker for ujust recipes
[group("utilities")]
pick:
    #!/usr/bin/env bash
    set -euo pipefail

    if [[ -x /usr/bin/ujust-picker ]]; then
        exec /usr/bin/ujust-picker
    else
        echo "ujust-picker not found at /usr/bin/ujust-picker. Falling back to list view." >&2
        just --choose
    fi
