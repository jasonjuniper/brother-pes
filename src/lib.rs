// brother-pes: native Brother embroidery (.pes) output.
// Copyright (C) 2026 brother-pes contributors
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License as published by the Free
// Software Foundation, either version 3 of the License, or (at your option)
// any later version.
//
// This program is distributed in the hope that it will be useful, but WITHOUT
// ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or
// FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License for
// more details.
//
// You should have received a copy of the GNU General Public License along with
// this program. If not, see <https://www.gnu.org/licenses/>.
//
// The crate is GPL-3.0-or-later because charts/ carries thread palettes from
// Ink/Stitch under those terms; see charts/PROVENANCE.md.

//! Native Brother embroidery (`.pes`) output.
//!
//! The format layer was reverse-engineered from Brother-authored files, not
//! from documentation. Where the two public reverse-engineering sources
//! disagree with those files, the files won; [`pes`] records each case. One
//! finding corrects **both** published sources: the stitch list begins at
//! `PEC+0x210`, not `0x214`.
//!
//! # Scope
//!
//! This crate takes **polylines** and produces a `.pes` file. It deliberately
//! does not parse SVG or flatten curves: an editor that already owns curve
//! maths (Graphite's `bezier-rs`, Inkscape's path handling) should flatten once
//! and hand the result over. Carrying a second curve implementation here would
//! be a second thing to keep correct.
//!
//! # Quick start
//!
//! ```
//! use brother_pes::{Design, Shape, ColorIndex};
//!
//! let outline = vec![(0.0, 0.0), (400.0, 0.0), (400.0, 400.0), (0.0, 400.0), (0.0, 0.0)];
//!
//! let mut design = Design::new("SQUARE");
//! design.push(Shape::fill(vec![outline.clone()], [0xEC, 0x00, 0x00]));
//! design.push(Shape::stroke(outline, [0x00, 0x00, 0x00], 15.0));
//!
//! let pattern = design.to_pattern().unwrap();
//! let bytes = brother_pes::pes_bytes(&pattern).unwrap();
//! assert_eq!(&bytes[0..8], b"#PES0001");
//! # let _ = ColorIndex::default();
//! ```
//!
//! # What this does not do
//!
//! * **Pull compensation is a flat amount, not a fabric model.** Satin is
//!   widened by one number for the whole design and fills are not compensated.
//!   The default suits stabilised woven; knits pull harder. Test on scrap.
//! * **No stitch-out verification.** Files produced here agree with
//!   Brother's own output on every invariant measured, which is not the same
//!   as having been sewn.
//! * **PE-Design may preview the design as empty.** This writer emits the
//!   minimal header machines actually read, not the `CEmbOne`/`CSewSeg` section
//!   PE-Design wants. Machines stitch it correctly either way.
//! * **The inward offset used for underlay is crude** and can self-intersect on
//!   deeply concave shapes.

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod chart;
pub mod design;
pub mod palette;
pub mod pes;
pub mod stitches;

pub use chart::{thread_list, thread_list_text, BundledChart, ChartError, ChartThread, ThreadAssignment, ThreadChart};
pub use design::{Design, DesignError, Settings, Shape, ShapeKind};
pub use palette::{ColorIndex, Thread, PALETTE};
pub use pes::{build_pec, encode_stitches, pes_bytes, read_pes, write_pes, Block, Bounds, ParsedPes, Pattern, PesError, Point};
pub use stitches::Pt;

/// Convert millimetres to the 0.1 mm units used throughout.
#[inline]
pub fn mm(v: f64) -> f64 {
	v * 10.0
}

/// Convert 0.1 mm units back to millimetres.
#[inline]
pub fn to_mm(v: f64) -> f64 {
	v / 10.0
}
