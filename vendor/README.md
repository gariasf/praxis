# Vendored crates

Copies of published crates that carry fixes Praxis needs before a release
has them. Each is the crate exactly as crates.io serves it, plus the changes
listed below, wired in through `[patch.crates-io]` in `Cargo.toml`. A copy
is deleted, with its `[patch.crates-io]` entry, by the version bump whose
release carries its fixes, which also rewrites what names the copy:
CLAUDE.md's Stack, the tree in `docs/agents/project-shape.md`, ADR 0007 and
the row of `docs/research/wgpu-capability-matrix.md` that names it.

## wgpu-core 31.0.1

- **Source:** crates.io `wgpu-core` 31.0.1, the `.crate` whose SHA-256 in
  the crates.io index is
  `6db6d9be1e22e62742c9471baaa551f6a24accc60ae49deb1c57e43555072827`. Its
  `.cargo_vcs_info.json` names gfx-rs/wgpu's
  `c1581b33f57e9fa48a2fa9dcaa2f7d367abd4951`.
- **Licence:** MIT OR Apache-2.0, `LICENSE.MIT` and `LICENSE.APACHE`
  beside it.
- **Applied:** three lines of Praxis's own in
  `src/command/ray_tracing.rs`, `set_acceleration_structure_dependencies`:
  a command buffer that builds a TLAS names that TLAS's BLASes among its
  acceleration structure dependencies again, as wgpu-core 30 did. gfx-rs/wgpu
  [`8392a3bc534f15b9265c2e52485f7c16766693a3`](https://github.com/gfx-rs/wgpu/commit/8392a3bc534f15b9265c2e52485f7c16766693a3),
  "Avoid overlapping locks in `set_acceleration_structure_dependencies`"
  (gfx-rs/wgpu#9479, merged into trunk 2026-09-18), replaced them there
  with the BLASes the command buffer builds, and trunk read the same on
  2026-12-08, when it was reported as
  [gfx-rs/wgpu#11311](https://github.com/gfx-rs/wgpu/issues/11311). Metal makes those dependencies resident for the command
  buffer, and its TLAS instances name their BLASes by resource ID, so
  without the lines a TLAS built in a command buffer that neither builds
  nor binds its BLASes can hold Instances no ray hits: on the M4 Pro the
  static TLAS lost a streamed Chunk's shadows in seven of nine runs of
  `a_far_proxy_casts_and_takes_its_chunks_shadows_and_a_swap_is_traced_within_ten_frames`
  and five of `world`'s Goldens moved, and with the lines eight of eight
  runs pass and every Golden is bit-exact.

To check the copy against its source, extract the `.crate` from crates.io
and diff it against this directory: the only difference is the lines above.
