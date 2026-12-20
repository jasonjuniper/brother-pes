//! Turning shapes into a stitch pattern.
//!
//! This is the layer an editor calls: hand it flattened rings and strokes with
//! colours, get a [`Pattern`] back. Everything is in 0.1 mm units.

use crate::palette::ColorIndex;
use crate::pes::{Pattern, JUMP_THRESHOLD};
use crate::stitches::{self, Pt};

/// What a shape should become in thread.
#[derive(Debug, Clone, PartialEq)]
pub enum ShapeKind {
	/// A filled region. Rings are closed polylines; the even-odd rule decides
	/// what is inside, so holes are simply extra rings.
	Fill { rings: Vec<Vec<Pt>> },
	/// A stroked path of the given width in 0.1 mm units.
	Stroke { path: Vec<Pt>, width: f64 },
}

/// One shape and the colour it is sewn in.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
	pub kind: ShapeKind,
	/// sRGB. Matched to the nearest Brother thread when the pattern is built.
	pub rgb: [u8; 3],
}

impl Shape {
	pub fn fill(rings: Vec<Vec<Pt>>, rgb: [u8; 3]) -> Self {
		Shape { kind: ShapeKind::Fill { rings }, rgb }
	}

	pub fn stroke(path: Vec<Pt>, rgb: [u8; 3], width: f64) -> Self {
		Shape {
			kind: ShapeKind::Stroke { path, width },
			rgb,
		}
	}
}

/// Digitising parameters. The defaults suit ordinary garment work.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
	/// Distance between fill rows.
	pub fill_spacing: f64,
	/// Fill direction in degrees.
	pub fill_angle: f64,
	/// Stitch length along a fill row.
	pub fill_stitch_len: f64,
	/// Rows with this many stitches' worth of stagger before repeating.
	pub fill_stagger: usize,
	/// Regions smaller than this (in square 0.1 mm units) are skipped rather
	/// than filled; a fill in a tiny region is just a knot.
	pub min_fill_area: f64,
	/// Lay a centre-walk underlay inside fills first.
	pub underlay: bool,
	/// How far inside the edge the underlay runs.
	pub underlay_inset: f64,
	/// Running-stitch length.
	pub run_stitch_len: f64,
	/// Spacing between satin penetrations.
	pub satin_density: f64,
	/// Strokes wider than this become a running stitch down the centre instead
	/// of satin: satin much past 10 mm has floats long enough to snag.
	pub satin_max_width: f64,
	/// Added to every satin column's total width to cancel the pull of the
	/// stitches, in 0.1 mm units. See [`stitches::compensated_width`].
	///
	/// This applies to satin only. Fills pull as well, but correcting a fill
	/// means offsetting its boundary outward, which is a different operation
	/// with its own failure at sharp corners -- see the crate README.
	pub pull_compensation: f64,
	/// Penetrations closer than this are dropped.
	pub min_stitch: f64,
	/// Moves longer than this inside a block become jumps.
	pub jump_threshold: i32,
	/// Merge neighbouring blocks of the same colour, saving a colour change.
	pub merge_adjacent: bool,
	/// Scale so the finished stitching is this wide, in 0.1 mm units.
	pub target_width: Option<f64>,
	/// Scale so the finished stitching is this tall. Ignored if `target_width`
	/// is set.
	pub target_height: Option<f64>,
}

impl Default for Settings {
	fn default() -> Self {
		Settings {
			fill_spacing: stitches::FILL_SPACING,
			fill_angle: 0.0,
			fill_stitch_len: stitches::FILL_STITCH_LEN,
			fill_stagger: 4,
			min_fill_area: 400.0, // 4 mm^2
			underlay: true,
			underlay_inset: stitches::UNDERLAY_INSET,
			run_stitch_len: stitches::RUN_STITCH_LEN,
			satin_density: stitches::SATIN_DENSITY,
			satin_max_width: 100.0, // 10 mm
			pull_compensation: stitches::PULL_COMPENSATION,
			min_stitch: stitches::MIN_STITCH,
			jump_threshold: JUMP_THRESHOLD,
			merge_adjacent: true,
			target_width: None,
			target_height: None,
		}
	}
}

/// A set of shapes to be digitised together.
#[derive(Debug, Clone, PartialEq)]
pub struct Design {
	pub name: String,
	pub shapes: Vec<Shape>,
	pub settings: Settings,
}

/// Why a design could not be turned into stitches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesignError {
	/// No shapes at all.
	NoShapes,
	/// Shapes were present but produced no stitches -- every region too small,
	/// or every path degenerate.
	NothingStitchable,
}

impl core::fmt::Display for DesignError {
	fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
		match self {
			DesignError::NoShapes => write!(f, "design contains no shapes"),
			DesignError::NothingStitchable => write!(
				f,
				"nothing stitchable: every region was below the minimum fill \
                 area or every path was degenerate"
			),
		}
	}
}

impl std::error::Error for DesignError {}

/// Twice the enclosed area of a ring; sign gives the winding direction.
fn ring_area2(ring: &[Pt]) -> f64 {
	let n = ring.len();
	if n < 3 {
		return 0.0;
	}
	let mut a = 0.0;
	for i in 0..n {
		let (x1, y1) = ring[i];
		let (x2, y2) = ring[(i + 1) % n];
		a += x1 * y2 - x2 * y1;
	}
	a
}

impl Design {
	pub fn new(name: impl Into<String>) -> Self {
		Design {
			name: name.into(),
			shapes: Vec::new(),
			settings: Settings::default(),
		}
	}

	pub fn with_settings(mut self, settings: Settings) -> Self {
		self.settings = settings;
		self
	}

	pub fn push(&mut self, shape: Shape) -> &mut Self {
		self.shapes.push(shape);
		self
	}

	/// Stitch one shape at a given scale, returning points in 0.1 mm units.
	fn stitch_shape(&self, shape: &Shape, scale: f64) -> Vec<Pt> {
		let s = &self.settings;
		let sc = |p: &Pt| (p.0 * scale, p.1 * scale);
		match &shape.kind {
			ShapeKind::Fill { rings } => {
				let rings: Vec<Vec<Pt>> = rings.iter().map(|r| r.iter().map(sc).collect()).collect();
				let outer = rings.first().map(|r| ring_area2(r).abs() / 2.0).unwrap_or(0.0);
				if outer < s.min_fill_area {
					return Vec::new();
				}
				let mut pts = Vec::new();
				if s.underlay {
					pts.extend(stitches::centre_walk_underlay(&rings, s.underlay_inset, s.run_stitch_len));
				}
				pts.extend(stitches::tatami_fill(&rings, s.fill_angle, s.fill_spacing, s.fill_stitch_len, s.fill_stagger));
				pts
			}
			ShapeKind::Stroke { path, width } => {
				let path: Vec<Pt> = path.iter().map(sc).collect();
				if path.len() < 2 {
					return Vec::new();
				}
				let w = width * scale;
				if w <= 0.0 {
					return Vec::new();
				}
				if w > s.satin_max_width {
					// too wide for satin; a centre run is the honest fallback
					stitches::running_stitch(&path, s.run_stitch_len)
				} else if w < s.min_stitch {
					// thinner than the machine can resolve: a single run
					stitches::running_stitch(&path, s.run_stitch_len)
				} else {
					// Compensation is applied here, after the kind of stitch has
					// been settled above on the drawn width, so that widening a
					// column can never quietly turn it into a running stitch.
					// NOT scaled: pull is a physical property of thread and cloth, so
					// the same 0.2 mm is lost whether the design is sewn at 20 mm or
					// 200 mm. Scaling it here would also feed back into the two-pass
					// target-size solve, which iterates on `scale`.
					let sewn = stitches::compensated_width(w, s.pull_compensation, s.satin_max_width);
					stitches::satin_column(&path, sewn, s.satin_density)
				}
			}
		}
	}

	fn build(&self, scale: f64) -> Vec<(Vec<Pt>, [u8; 3])> {
		self.shapes.iter().map(|sh| (self.stitch_shape(sh, scale), sh.rgb)).filter(|(pts, _)| pts.len() >= 2).collect()
	}

	/// Digitise into a [`Pattern`] ready for [`crate::pes_bytes`].
	///
	/// When a target size is set it is the size of the finished **stitching**,
	/// not of the input geometry. Satin straddles its path and reaches half a
	/// stroke width beyond it, so the two differ -- by 1.6 mm on the artwork
	/// this was developed against, which is enough to miss a hoop. The scale is
	/// therefore measured against the real stitch extent and corrected in a
	/// second pass; everything scales linearly, so one pass lands exact.
	pub fn to_pattern(&self) -> Result<Pattern, DesignError> {
		if self.shapes.is_empty() {
			return Err(DesignError::NoShapes);
		}

		let scale = 1.0f64;
		let mut blocks = self.build(scale);
		if blocks.is_empty() {
			return Err(DesignError::NothingStitchable);
		}

		let target = self.settings.target_width.or(self.settings.target_height);
		if let Some(target) = target {
			let by_width = self.settings.target_width.is_some();
			let extent = |bs: &[(Vec<Pt>, [u8; 3])]| -> f64 {
				let vals = bs.iter().flat_map(|(p, _)| p.iter());
				let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
				for p in vals {
					let v = if by_width { p.0 } else { p.1 };
					lo = lo.min(v);
					hi = hi.max(v);
				}
				hi - lo
			};
			// The stitched extent is AFFINE in the scale, not proportional:
			//
			//     extent(s) = s * geometry + pull_compensation
			//
			// because compensation is an absolute amount of cloth and does not
			// scale with the design. A single ratio correction assumes a line
			// through the origin, so it lands short by very nearly that
			// constant -- 0.2 mm, every time, which is the whole of the
			// default. So measure two points and solve the actual line.
			let s0 = scale;
			let a0 = extent(&blocks);
			if a0 > 1e-9 && target > 0.0 {
				let s1 = s0 * (target / a0);
				if (s1 - s0).abs() > 1e-9 && s1 > 0.0 {
					let b1 = self.build(s1);
					if b1.is_empty() {
						return Err(DesignError::NothingStitchable);
					}
					let a1 = extent(&b1);
					// gradient in output units per unit of scale, and the part
					// that does not move when the scale does
					let g = (a1 - a0) / (s1 - s0);
					let c = a0 - g * s0;
					let s2 = if g.abs() > 1e-9 { (target - c) / g } else { s1 };
					// Only the blocks are consumed from here; the scale that produced
					// them is not needed again.
					blocks = if s2 > 0.0 && (s2 - s1).abs() > 1e-9 {
						let b2 = self.build(s2);
						if b2.is_empty() {
							return Err(DesignError::NothingStitchable);
						}
						b2
					} else {
						b1
					};
				}
			}
		}

		let mut pattern = Pattern::new(self.name.clone());
		for (pts, rgb) in &blocks {
			let q = stitches::quantise(pts);
			pattern.add(q, ColorIndex::nearest(*rgb));
		}
		if pattern.blocks.is_empty() {
			return Err(DesignError::NothingStitchable);
		}
		if self.settings.merge_adjacent {
			pattern.merge_adjacent();
		}
		Ok(pattern)
	}
}

/// Pre-flight numbers for a pattern.
///
/// A file can satisfy every format invariant and still sew badly. These are the
/// two numbers that actually catch that: on the reference artwork they exposed
/// 171 stitches sewn straight across the design (disjoint fill regions being
/// joined instead of jumped) and 884 penetrations under 0.6 mm, both after the
/// format tests were already green.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stats {
	pub stitches: usize,
	pub color_changes: usize,
	/// Stitches longer than the machine's 12.7 mm maximum that are **not**
	/// encoded as jumps. Should be zero.
	pub over_max: usize,
	/// Penetrations closer together than 0.6 mm. Causes thread breaks.
	pub under_min: usize,
	pub width: i32,
	pub height: i32,
}

/// Measure a pattern the way the encoder will see it.
///
/// The jump threshold is taken from the encoder rather than passed in, so this
/// cannot drift out of step with what is actually written -- measuring with a
/// different threshold than the encoder uses is how a clean report hides a
/// design that sews across itself.
pub fn stats(pattern: &Pattern) -> Stats {
	let mut st = Stats {
		color_changes: pattern.live_blocks().count().saturating_sub(1),
		..Default::default()
	};
	if let Some(b) = pattern.bounds() {
		st.width = b.width();
		st.height = b.height();
	}
	for block in pattern.live_blocks() {
		st.stitches += block.points.len();
		for w in block.points.windows(2) {
			let (dx, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
			let longest = dx.abs().max(dy.abs());
			if longest > JUMP_THRESHOLD {
				continue; // the encoder will emit this as a jump
			}
			if longest > crate::pes::MAX_STITCH {
				st.over_max += 1;
			}
			let d2 = (dx as f64).hypot(dy as f64);
			if d2 > 0.0 && d2 < stitches::MIN_STITCH {
				st.under_min += 1;
			}
		}
	}
	st
}

#[cfg(test)]
mod tests {
	use super::*;

	fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Pt> {
		vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)]
	}

	#[test]
	fn empty_design_is_an_error() {
		assert_eq!(Design::new("X").to_pattern().unwrap_err(), DesignError::NoShapes);
	}

	#[test]
	fn a_region_below_the_minimum_area_is_skipped() {
		let mut d = Design::new("TINY");
		d.push(Shape::fill(vec![rect(0.0, 0.0, 5.0, 5.0)], [0, 0, 0]));
		assert_eq!(d.to_pattern().unwrap_err(), DesignError::NothingStitchable);
	}

	#[test]
	fn fill_and_stroke_produce_blocks() {
		let r = rect(0.0, 0.0, 400.0, 400.0);
		let mut d = Design::new("SQ");
		d.push(Shape::fill(vec![r.clone()], [0xEC, 0x00, 0x00]));
		d.push(Shape::stroke(r, [0x00, 0x00, 0x00], 15.0));
		let pat = d.to_pattern().unwrap();
		assert_eq!(pat.color_table(), vec![5, 20]);
		assert!(pat.stitch_count() > 100);
	}

	#[test]
	fn target_width_is_hit_exactly() {
		// Includes a stroke, so the stitch extent exceeds the path extent and
		// the naive one-pass scale would overshoot.
		let r = rect(0.0, 0.0, 400.0, 400.0);
		for target_mm in [40.0f64, 80.0, 120.0] {
			let mut d = Design::new("SZ");
			d.push(Shape::fill(vec![r.clone()], [0xEC, 0x00, 0x00]));
			d.push(Shape::stroke(r.clone(), [0x00, 0x00, 0x00], 16.0));
			d.settings.target_width = Some(target_mm * 10.0);
			let pat = d.to_pattern().unwrap();
			let b = pat.bounds().unwrap();
			let got = b.width() as f64 / 10.0;
			// within one unit of the 0.1 mm grid
			assert!((got - target_mm).abs() <= 0.15, "asked {target_mm} mm, got {got} mm");
		}
	}

	/// A straight horizontal stroke sews a column whose bbox height IS the
	/// width it came out at, which is what makes this measurable at all.
	fn sewn_width_of_a_bar(drawn: f64, compensation: f64) -> f64 {
		let mut d = Design::new("BAR");
		d.push(Shape::stroke(vec![(0.0, 0.0), (1000.0, 0.0)], [0, 0, 0], drawn));
		d.settings.pull_compensation = compensation;
		d.to_pattern().unwrap().bounds().unwrap().height() as f64
	}

	#[test]
	fn the_default_is_two_tenths_of_a_millimetre() {
		// Not zero on purpose: an uncompensated column sews out narrow.
		assert_eq!(Settings::default().pull_compensation, 2.0);
		assert_eq!(stitches::PULL_COMPENSATION, 2.0);
	}

	#[test]
	fn pull_compensation_widens_the_sewn_column() {
		assert_eq!(sewn_width_of_a_bar(40.0, 0.0), 40.0);
		assert_eq!(sewn_width_of_a_bar(40.0, 2.0), 42.0);
		assert_eq!(sewn_width_of_a_bar(40.0, 10.0), 50.0);
	}

	#[test]
	fn zero_compensation_reproduces_the_uncompensated_column() {
		// The regression guard: with the feature off, geometry is untouched.
		// An even width lands exactly; an odd one puts the two sides on
		// half-units and the 0.1 mm grid takes it to the next whole unit, so
		// that case is checked to the grid rather than to the millimetre.
		for drawn in [8.0f64, 40.0, 60.0] {
			assert_eq!(sewn_width_of_a_bar(drawn, 0.0), drawn, "even drawn {drawn}");
		}
		for drawn in [15.0f64, 99.0] {
			let got = sewn_width_of_a_bar(drawn, 0.0);
			assert!((got - drawn).abs() <= 1.0, "odd drawn {drawn} gave {got}");
		}
	}

	#[test]
	fn pull_compensation_is_absolute_rather_than_scaled() {
		// Pull is a property of thread and cloth: the same 1 mm is lost at any
		// finished size. A compensation that scaled with the design would be
		// wrong everywhere except 1:1 -- and 1:1 is what gets eyeballed.
		let drawn = 40.0;
		let comp = 10.0; // 1 mm
		for (target_mm, scale) in [(40.0f64, 0.4f64), (80.0, 0.8), (200.0, 2.0)] {
			let mut d = Design::new("SCALED");
			d.push(Shape::stroke(vec![(0.0, 0.0), (1000.0, 0.0)], [0, 0, 0], drawn));
			d.settings.pull_compensation = comp;
			d.settings.target_width = Some(target_mm * 10.0);
			let got = d.to_pattern().unwrap().bounds().unwrap().height() as f64;
			let want = drawn * scale + comp;
			assert!((got - want).abs() <= 1.0, "at {target_mm} mm wanted {want} units, got {got}");
			// and the scaled-compensation answer must NOT be what we got
			let if_scaled = drawn * scale + comp * scale;
			if (want - if_scaled).abs() > 1.5 {
				assert!((got - if_scaled).abs() > 1.0, "at {target_mm} mm compensation was scaled: {got}");
			}
		}
	}

	#[test]
	fn a_fill_only_design_is_untouched_by_compensation() {
		// Compensation applies to satin and nothing else, so artwork made only
		// of fills is byte-identical whatever it is set to. That is the
		// intended behaviour and not a wiring fault, which is worth pinning:
		// the obvious end-to-end check is to export real artwork at two
		// settings and diff it, and on a fill-only file that diff is empty.
		let r = rect(0.0, 0.0, 400.0, 400.0);
		let encode = |comp: f64| {
			let mut d = Design::new("FILLONLY");
			d.push(Shape::fill(vec![r.clone()], [0xEC, 0x00, 0x00]));
			d.settings.pull_compensation = comp;
			crate::pes_bytes(&d.to_pattern().unwrap()).unwrap()
		};
		assert_eq!(encode(0.0), encode(2.0));
		assert_eq!(encode(0.0), encode(20.0));
		// and the same design WITH a stroke does change, so the comparison
		// above is capable of telling the difference
		let with_stroke = |comp: f64| {
			let mut d = Design::new("STROKED");
			d.push(Shape::fill(vec![r.clone()], [0xEC, 0x00, 0x00]));
			d.push(Shape::stroke(r.clone(), [0x00, 0x00, 0x00], 16.0));
			d.settings.pull_compensation = comp;
			crate::pes_bytes(&d.to_pattern().unwrap()).unwrap()
		};
		assert_ne!(with_stroke(0.0), with_stroke(20.0));
	}

	#[test]
	fn pull_compensation_does_not_change_the_kind_of_stitch() {
		// A column just inside the snag limit must stay a column when widened,
		// not silently become a running stitch down its centre.
		let mut d = Design::new("EDGE");
		d.push(Shape::stroke(vec![(0.0, 0.0), (1000.0, 0.0)], [0, 0, 0], 99.0));
		d.settings.satin_max_width = 100.0;
		d.settings.pull_compensation = 20.0; // would exceed the limit uncapped
		let h = d.to_pattern().unwrap().bounds().unwrap().height();
		assert!(h > 0, "widening turned the column into a running stitch");
		assert_eq!(h, 100, "clamped to the snag limit, not past it");
	}

	#[test]
	fn target_size_still_lands_with_heavy_compensation() {
		// The affine solve is what makes this hold. With the old ratio solve
		// every one of these came out short by almost exactly the
		// compensation, which at 1 mm is ten times the 0.1 mm grid and so is
		// not something rounding could explain away.
		let r = rect(0.0, 0.0, 400.0, 400.0);
		for comp in [0.0f64, 2.0, 10.0] {
			for target_mm in [20.0f64, 40.0, 80.0, 120.0, 200.0] {
				let mut d = Design::new("HC");
				d.push(Shape::fill(vec![r.clone()], [0xEC, 0x00, 0x00]));
				d.push(Shape::stroke(r.clone(), [0x00, 0x00, 0x00], 16.0));
				d.settings.pull_compensation = comp;
				d.settings.target_width = Some(target_mm * 10.0);
				let got = d.to_pattern().unwrap().bounds().unwrap().width() as f64;
				let err = got - target_mm * 10.0;
				println!("comp {comp:>4} mm/10  target {target_mm:>5} mm  ->  {got:>5} units  err {err:+.0}");
				assert!(err.abs() <= 1.0, "comp {comp}, target {target_mm} mm: off by {err} units");
			}
		}
	}

	#[test]
	fn merge_adjacent_saves_a_colour_change() {
		let r = rect(0.0, 0.0, 400.0, 400.0);
		let mut d = Design::new("M");
		d.push(Shape::fill(vec![r.clone()], [0xEC, 0x00, 0x00]));
		d.push(Shape::stroke(r.clone(), [0xEC, 0x00, 0x00], 15.0));
		d.settings.merge_adjacent = true;
		assert_eq!(d.to_pattern().unwrap().blocks.len(), 1);
		d.settings.merge_adjacent = false;
		assert_eq!(d.to_pattern().unwrap().blocks.len(), 2);
	}

	#[test]
	fn a_too_wide_stroke_falls_back_to_a_running_stitch() {
		let path = vec![(0.0, 0.0), (400.0, 0.0)];
		let mut d = Design::new("W");
		d.push(Shape::stroke(path, [0, 0, 0], 300.0)); // 30 mm
		d.settings.satin_max_width = 100.0;
		let pat = d.to_pattern().unwrap();
		// a running stitch stays on the path, so the design has no height
		assert_eq!(pat.bounds().unwrap().height(), 0);
	}

	#[test]
	fn stats_report_a_clean_design() {
		let r = rect(0.0, 0.0, 600.0, 400.0);
		let mut d = Design::new("CLEAN");
		d.push(Shape::fill(vec![r], [0x00, 0x70, 0x04]));
		let pat = d.to_pattern().unwrap();
		let st = stats(&pat);
		assert!(st.stitches > 50);
		assert_eq!(st.over_max, 0, "no over-long stitches outside jumps");
		assert_eq!(st.under_min, 0, "no stitches under 0.6 mm");
	}

	#[test]
	fn disjoint_fills_do_not_sew_across_the_design() {
		// Two separated squares in one colour. Without the jump threshold the
		// join between them is sewn as a visible line across the gap.
		let mut d = Design::new("TWO");
		d.push(Shape::fill(vec![rect(0.0, 0.0, 200.0, 200.0)], [0, 0, 0]));
		d.push(Shape::fill(vec![rect(800.0, 0.0, 1000.0, 200.0)], [0, 0, 0]));
		let pat = d.to_pattern().unwrap();
		let st = stats(&pat);
		assert_eq!(st.over_max, 0, "the crossing must be a jump, not stitches");
	}
}
