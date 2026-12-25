#!/bin/bash
# regions.py under Blender: the EV table of the variants named.
# Usage: scripts/prototype-1473/regions.sh <kept Cycles directory> <captures directory> <variant>...
"${PRAXIS_BLENDER:-/Applications/Blender.app/Contents/MacOS/Blender}" -b --factory-startup --python-exit-code 1 \
    --python "$(dirname "$0")/regions.py" -- "$@" 2>&1 | sed -n -e 's/^ROW //p' -e '/Error/p'
