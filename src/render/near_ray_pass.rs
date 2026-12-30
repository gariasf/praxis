//! The near rays: a few short rays from one pixel of each tile, which find how
//! much of the light the Probes give that pixel stands past the surfaces near
//! it, and how much those send back: the light at a surface split into a near
//! and a far field [ref:arikan-2005-near-and-far-fields], the Probes the far
//! one, with a reach that follows their spacing
//! [ref:kuenlin-2024-snowdrop-rays-to-twice-the-spacing]. They are complete
//! each frame, with no history (ADR 0008), and a filter averages the tiles.

/// Rays each tile traces.
pub(crate) const NEAR_RAYS: u32 = 2;

/// Pixels along each side of a tile.
pub(crate) const NEAR_RAY_TILE: u32 = 8;

/// Tiles along each side of the window whose rays all differ, and which the
/// filter averages.
pub(crate) const NEAR_RAY_WINDOW: u32 = 8;
