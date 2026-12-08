# Several static TLASes by Chunk group: the prototype's runs

This branch is a prototype, never merged. It splits the static Instances over
several static TLASes behind an environment switch; these scripts are the
runs that priced it. On the RTX 2070 SUPER, run
`bash scripts/static-tlas-groups/rounds.sh` and post `target/static-tlas-groups/tables.md`.

## The switch

- `PRAXIS_STATIC_TLAS_SPLIT=<grid>x<block>[:<near capacity>[:<far capacity>]]`:
  `grid`² static TLASes for the Chunks' Instances and one more for the Far
  proxies. A Chunk's group is its block's coordinates modulo `grid`, a block
  being `block` Chunks on a side. Unset, the engine runs as `main` does.
- `PRAXIS_STATIC_TLAS_BOUNDS=off`: trace every TLAS, whatever the ray. On by
  default: a ray skips a TLAS whose box it misses.
- At exit each static TLAS prints `PROBE static_tlas group=… capacity=…
  most_entries=… left_out=…` on stderr.

## The M4 Pro's runs

From the checkout, on a quiet machine, with the release build as
`target/release/praxis`:

```
caffeinate -dims bash scripts/static-tlas-groups/turn.sh <directory>/traverse-turn 3 traverse \
  none 2x2:132360:1024 3x1:90000:1024 3x2:132360:1024
caffeinate -dims bash scripts/static-tlas-groups/turn.sh <directory>/bench-turn 3 bench \
  none 2x2:132360:1024 3x1:90000:1024 3x2:132360:1024 3x1:90000:1024+off
python3 scripts/static-tlas-groups/bench_tables.py <directory>/bench-turn
python3 scripts/static-tlas-groups/tables.py none=<csv> 2x2=<csv> 3x1=<csv> 3x2=<csv>
```

`tables.py` takes one round's traversal CSVs, a column a run.
