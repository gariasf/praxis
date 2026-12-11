# Fewer static TLAS entries: the prototype's runs

This branch is a prototype, never merged. It cuts the entries a static TLAS
build holds in two ways, each behind an environment switch; these scripts
are the runs that priced them. On the RTX 2070 SUPER, run
`bash scripts/fewer-static-tlas-entries/rounds.sh` and post
`target/fewer-static-tlas-entries/tables.md`.

## The switches

Unset, the engine runs as `main` does, but for one more storage buffer in
the Ray scene's group, which the Capability floor's limit of ten storage
buffers a stage would refuse in the shadow mask pass: the floor asks for 11
on this branch.

- `PRAXIS_STATIC_TLAS_MERGE=<largest radius, metres>:<most triangles>`, D1.
  A Chunk's static Instances whose Mesh is no Far proxy's, has no Thin
  Primitive, is not refitted, has at most `<most triangles>` in its BLAS and
  is placed with a bounding sphere of at most `<largest radius>` merge into
  one BLAS for the Chunk, a geometry each, placed from the first by a
  transform; the Chunk takes one entry for them. Its custom data is a bit
  over the first slot of the Chunk's range, and a slot table holds each
  geometry's slot, which the ray tracing reads, so a hit reads its Instance
  as before. The merged BLASes are counted in the ledger at the driver's
  size for one geometry of all their triangles, uncompacted.
- `PRAXIS_STATIC_TLAS_CULL=<radius per metre>[:<slack, metres>]`, D2. A
  static Instance but a Far proxy's is left out while its bounding sphere's
  radius is under `<radius per metre>` times its distance from the camera's
  Anchor at the last judgement, less the slack (320 m by default, the
  farthest the camera moves before it judges again). Every Instance is
  judged again when the camera's Anchor strays a Chunk's edge from where it
  last judged.
- At exit the static TLAS prints `PROBE static_tlas capacity=…
  most_entries=… left_out=…`, then the merged groups and members, or the
  most Instances culled.
- `PRAXIS_PROBE_TRAVERSE=<csv>` and `PRAXIS_PROBE_FRAMES=<prefix>` write a
  row a frame of `praxis traverse` and `praxis bench`, with the entries of
  the static TLAS build each frame submits and the geometries of the merged
  BLASes it builds.

## The M4 Pro's runs

From the checkout, on a quiet machine, with the release build as
`target/release/praxis`:

```
caffeinate -dims bash scripts/fewer-static-tlas-entries/turn.sh <directory>/bench 3 bench none merge=2:1000 cull=0.01
caffeinate -dims bash scripts/fewer-static-tlas-entries/turn.sh <directory>/traverse 3 traverse none merge=2:1000 cull=0.01
python3 scripts/fewer-static-tlas-entries/bench_tables.py <directory>/bench
python3 scripts/fewer-static-tlas-entries/tables.py none=<csv> merge=<csv> cull=<csv>
```

`tables.py` takes one round's traversal CSVs, a column a run.
