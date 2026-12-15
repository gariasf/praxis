#!/bin/zsh
# Runs `praxis stability` on each variant: main, each remedy and the pairs
# named, every variant an environment switch of one build.
# Usage: prototype-1373/stability.sh <output directory> <path> [<variant>...]
# Set PRAXIS_STABILITY_CONVERGED=1 to score motion against a reference
# converged on every frame.
set -eu -o pipefail
output_directory=$1; motion_path=$2; shift 2
variants=($@)
(( $#variants )) || variants=(main entering_first warm_start tracking_window forward_pull)
mkdir -p $output_directory
for variant in $variants; do
  variant_directory=$output_directory/$motion_path/$variant
  mkdir -p $variant_directory
  switches=()
  for remedy in ${(s:+:)variant}; do
    [[ $remedy == main ]] || switches+=(PRAXIS_PROBE_${(U)remedy}=1)
  done
  echo "== $motion_path $variant (${switches[*]:-none})"
  env $switches PRAXIS_STABILITY_SERIES=$variant_directory RUST_LOG=praxis=warn \
    target/release/praxis stability $motion_path | tee $variant_directory/table.md
done
