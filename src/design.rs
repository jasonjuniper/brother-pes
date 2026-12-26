//! Turning shapes into a stitch pattern.
//!
//! This is the layer an editor calls: hand it flattened rings and strokes with
//! colours, get a [`Pattern`] back. Everything is in 0.1 mm units.

use crate::palette::ColorIndex;
use crate::pes::{Pattern, Point, JUMP_THRESHOLD};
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
	/// Sew the shapes of one colour in order of proximity rather than in the
	/// order they were given.
	///
	/// Shapes arrive in paint order, which has nothing to do with where they
	/// sit on the cloth, so consecutive shapes are usually far apart and every
	/// move between them exceeds `jump_threshold` and becomes a jump -- which
	/// most machines trim. Measured on an 800-dot drawing: 827 jumps, median
	/// gap 14.4 mm, nothing closer than 7.1 mm. Taking the same shapes in order
	/// of proximity leaves a median gap of 0.8 mm and 140 jumps.
	///
	/// Nothing is dragged across the cloth to achieve that. Short moves become
	/// ordinary stitches because they are short; genuinely distant shapes still
	/// exceed the threshold and are still jumped. Reordering is confined to
	/// runs of ONE colour, so the colour sequence, and therefore the colour
	/// table, is untouched, and shapes of one colour cannot hide one another.
	pub reorder: bool,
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
			reorder: true,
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
				// Measured on the DRAWN rings, before compensation, for the same
				// reason satin's width test is: compensation should change how a
				// region sews, never whether it is stitched at all. Otherwise a
				// shape too small to fill could be grown into being fillable,
				// and the threshold would depend on a correction setting.
				if outer < s.min_fill_area {
					return Vec::new();
				}
				// Compensate first, so the underlay sits inside the boundary
				// that is actually going to be sewn rather than the drawn one.
				let rings = stitches::compensate_rings(&rings, s.pull_compensation);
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
		// After merging, so a colour's regions are reordered across the whole
		// colour rather than only within the shape that produced them.
		if self.settings.reorder {
			let t = self.settings.jump_threshold;
			// min_stitch is applied again here, to the joins reordering creates
			for block in &mut pattern.blocks {
				block.points = reorder_runs(core::mem::take(&mut block.points), t, self.settings.min_stitch);
			}
		}
		Ok(pattern)
	}
}

/// Reorder the disjoint runs inside one colour block so the needle travels less.
///
/// A block's points are one long list, but the needle does not sew all of it:
/// wherever a move exceeds the jump threshold the machine lifts, jumps, and on
/// most machines trims. Those break points split the list into RUNS -- the
/// pieces actually sewn. This permutes the runs, and may sew one backwards,
/// so that each begins near where the last ended.
///
/// Working at run level rather than shape level is the whole point. A drawing
/// of 800 dots is usually ONE shape whose fill has 800 disjoint regions, not
/// 800 shapes, so reordering shapes finds nothing to do -- measured: 827 jumps
/// before, 817 after. The regions are inside the shape, and this is the level
/// that reaches them.
///
/// Nothing is dragged across the cloth. A move becomes a stitch only when it
/// is already shorter than the threshold; runs that really are far apart stay
/// jumps. Joining distant regions is the opposite fault and shows as a thread
/// sewn across the face of the design.
///
/// The split uses the same Chebyshev test as the encoder, so the runs here are
/// exactly the ones it will jump between.
///
/// Greedy nearest-neighbour, quadratic in the number of runs in a block.
fn reorder_runs(points: Vec<Point>, jump_threshold: i32, min_stitch: f64) -> Vec<Point> {
	// Integer points, and the encoder's own Chebyshev test, so the runs found
	// here are exactly the ones it will jump between -- not an approximation
	// of them computed before quantising.
	let breaks = |a: Point, b: Point| (b.0 - a.0).abs().max((b.1 - a.1).abs()) > jump_threshold;

	// split into the pieces the machine actually sews
	let mut runs: Vec<Vec<Point>> = Vec::new();
	let mut cur: Vec<Point> = Vec::new();
	for p in points {
		if let Some(&last) = cur.last() {
			if breaks(last, p) {
				runs.push(core::mem::take(&mut cur));
			}
		}
		cur.push(p);
	}
	if !cur.is_empty() {
		runs.push(cur);
	}
	if runs.len() < 3 {
		// nothing to gain, and the first run must stay first anyway
		return runs.into_iter().flatten().collect();
	}

	let dist2 = |a: Point, b: Point| {
		// i64: a design may span tens of thousands of units, and the square of
		// that overflows i32.
		let (dx, dy) = ((a.0 - b.0) as i64, (a.1 - b.1) as i64);
		dx * dx + dy * dy
	};

	// The first run stays where it is: the block has to start somewhere, and
	// starting elsewhere only moves the problem to the colour change before it.
	let mut out: Vec<Vec<Point>> = Vec::with_capacity(runs.len());
	let mut pending: Vec<Vec<Point>> = runs.split_off(1);
	let first = runs.pop().expect("runs had at least three entries");
	let mut at = *first.last().expect("a run is never empty");
	out.push(first);

	while !pending.is_empty() {
		let mut best = (i64::MAX, 0usize, false);
		for (k, run) in pending.iter().enumerate() {
			for &rev in &[false, true] {
				let entry = if rev { *run.last().expect("a run is never empty") } else { run[0] };
				let d = dist2(at, entry);
				if d < best.0 {
					best = (d, k, rev);
				}
			}
		}
		let (gap2, k, rev) = best;
		let mut run = pending.remove(k);
		if rev {
			run.reverse();
		}
		// Reordering parks each run's start next to the previous run's end, so
		// the joining move is often a fraction of a millimetre. A penetration
		// that short shreds thread and can deflect the needle, and the usual
		// min_stitch filter cannot catch it: that runs over each shape before
		// any of this, when the two runs were still far apart. Measured on an
		// 800-dot drawing, reordering alone took sub-0.6 mm stitches from 48 to
		// 389 -- so drop the run's first point and sew straight to its second.
		//
		// The needle is already within min_stitch of that point, so nothing
		// moves on the cloth. Only drop when a second point exists, and only
		// when the move that replaces it is not itself long enough to become a
		// jump -- otherwise removing one short stitch would add a trim.
		let close = gap2 < (min_stitch * min_stitch) as i64;
		if close && run.len() >= 2 {
			let next = run[1];
			let reach = (next.0 - at.0).abs().max((next.1 - at.1).abs());
			if reach <= jump_threshold {
				run.remove(0);
			}
		}
		at = *run.last().expect("a run is never empty");
		out.push(run);
	}

	out.into_iter().flatten().collect()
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

	/// Count the moves the encoder will turn into jumps, using its own test.
	fn jumps(pattern: &Pattern) -> usize {
		let mut n = 0;
		for b in &pattern.blocks {
			for w in b.points.windows(2) {
				if (w[1].0 - w[0].0).abs().max((w[1].1 - w[0].1).abs()) > JUMP_THRESHOLD {
					n += 1;
				}
			}
		}
		n
	}

	/// ONE fill shape holding a grid of small separate rings -- which is what a
	/// drawing of scattered dots actually is. Graphite hands a whole layer over
	/// as a single shape carrying every subpath, so the dots are regions inside
	/// one fill, not separate shapes.
	///
	/// The two numbers are chosen, not arbitrary, and three earlier fixtures got
	/// them wrong in three different ways:
	///
	/// * Separate shapes rather than one multi-ring fill. Reordering shapes
	///   handled it easily while the real artwork did not move: 827 jumps
	///   before, 817 after.
	/// * Dots 18 mm apart. No ordering can bring shapes closer than they are,
	///   so the jump count could not fall however well they were ordered.
	/// * Dots 2 mm apart. Then the fill simply sews from one to the next and
	///   there are almost no jumps to remove -- a baseline of 6.
	///
	/// What makes reordering pay is the structure the real artwork has: each dot
	/// is 2.5 mm across, so its fill is several rows about 0.4 mm apart, and the
	/// dots sit on a 12 mm pitch, 9.5 mm clear of each other -- past the jump
	/// threshold. Tatami scans rows across the WHOLE shape, so it takes one row
	/// of every dot before returning for the next, and nearly every move is a
	/// jump. The nearest unsewn piece is almost always the next row of the dot
	/// already under the needle.
	fn dot_grid(rgb: [u8; 3]) -> Shape {
		let mut rings = Vec::new();
		for row in 0..6 {
			for col in 0..6 {
				let (x, y) = (col as f64 * 120.0, row as f64 * 120.0);
				rings.push(rect(x, y, x + 25.0, y + 25.0));
			}
		}
		Shape::fill(rings, rgb)
	}

	#[test]
	fn reordering_removes_most_jumps() {
		let make = |reorder: bool| {
			let mut d = Design::new("DOTS");
			d.settings.reorder = reorder;
			d.push(dot_grid([0xED, 0x17, 0x1F]));
			let p = d.to_pattern().expect("should digitise");
			(jumps(&p), p.stitch_count())
		};

		let (jumps_plain, stitches_plain) = make(false);
		let (jumps_near, stitches_near) = make(true);

		// Control: the baseline must really be bad, or the comparison below is
		// against an already-good number and proves nothing.
		assert!(
			jumps_plain >= 20,
			"the unordered baseline should jump a lot; it jumped {jumps_plain} times"
		);
		// Reordering may now DROP a penetration -- the join it would otherwise
		// create is shorter than min_stitch, and the needle is already there --
		// but it must never invent one.
		assert!(
			stitches_near <= stitches_plain,
			"reordering must not add stitches: {stitches_near} vs {stitches_plain}"
		);

		assert!(
			jumps_near * 2 < jumps_plain,
			"reordering should remove most jumps: {jumps_near} vs {jumps_plain}"
		);
	}

	/// Count the penetrations closer together than `min_stitch`.
	fn too_short(pattern: &Pattern, min_stitch: f64) -> usize {
		let limit = (min_stitch * min_stitch) as i64;
		let mut n = 0;
		for b in &pattern.blocks {
			for w in b.points.windows(2) {
				let (dx, dy) = ((w[1].0 - w[0].0) as i64, (w[1].1 - w[0].1) as i64);
				if dx * dx + dy * dy < limit {
					n += 1;
				}
			}
		}
		n
	}

	#[test]
	fn reordering_does_not_add_short_stitches() {
		// Reordering parks each run's start beside the previous run's end, so
		// without care the join is a fraction of a millimetre -- a penetration
		// that shreds thread. On real artwork that took sub-0.6 mm stitches
		// from 48 to 389 before this was handled.
		let make = |reorder: bool| {
			let mut d = Design::new("SHORT");
			d.settings.reorder = reorder;
			d.push(dot_grid([0, 0, 0]));
			let p = d.to_pattern().expect("should digitise");
			let ms = d.settings.min_stitch;
			(too_short(&p, ms), p.stitch_count(), p.bounds().expect("the design has points"))
		};

		let (short_plain, _, bounds_plain) = make(false);
		let (short_near, _, bounds_near) = make(true);

		assert!(
			short_near <= short_plain,
			"reordering must not add stitches under min_stitch: {short_near} vs {short_plain}"
		);

		// Dropping a join must not move the design on the cloth. The point
		// removed was within min_stitch of where the needle already was, so the
		// extent may shrink by at most that, and must not grow at all.
		let slack = Settings::default().min_stitch as i32 + 1;
		let (p0, p1) = (bounds_plain, bounds_near);
		for (a, b, what) in [
			(p0.min_x, p1.min_x, "left"),
			(p0.min_y, p1.min_y, "top"),
			(p0.max_x, p1.max_x, "right"),
			(p0.max_y, p1.max_y, "bottom"),
		] {
			assert!(
				(a - b).abs() <= slack,
				"the {what} edge moved by {} units, more than min_stitch",
				(a - b).abs()
			);
		}
	}

	#[test]
	fn reordering_leaves_the_colour_sequence_alone() {
		let make = |reorder: bool| {
			let mut d = Design::new("MIX");
			d.settings.reorder = reorder;
			for rgb in [[0xED, 0x17, 0x1F], [0, 0, 0], [0xED, 0x17, 0x1F]] {
				d.push(dot_grid(rgb));
			}
			let p = d.to_pattern().expect("should digitise");
			p.blocks.iter().map(|b| b.color).collect::<Vec<_>>()
		};

		let plain = make(false);
		let sorted = make(true);
		// Control: there is really more than one colour to get wrong.
		assert!(
			plain.iter().collect::<std::collections::BTreeSet<_>>().len() >= 2,
			"the fixture should use more than one colour"
		);
		assert_eq!(sorted, plain, "reordering must not disturb the colour sequence");
	}

	#[test]
	fn a_block_still_starts_where_it_did() {
		// The first run is left in place on purpose: moving it only shifts the
		// long move onto the colour change before it.
		let make = |reorder: bool| {
			let mut d = Design::new("START");
			d.settings.reorder = reorder;
			d.push(dot_grid([0, 0, 0]));
			let p = d.to_pattern().expect("should digitise");
			p.blocks[0].points[0]
		};
		assert_eq!(make(true), make(false), "the first stitch of a block should not move");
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
	fn a_fill_only_design_IS_compensated_now() {
		// This replaces `a_fill_only_design_is_untouched_by_compensation`,
		// which pinned the OPPOSITE and was correct when it was written:
		// compensation reached satin and nothing else, so a fill-only file was
		// byte-identical at any setting. That was a documented limitation, not
		// an oversight, and removing it is the change this test now guards.
		//
		// Why it had to change: a fill pulls in exactly as a satin column does,
		// and a satin border drawn around a compensated fill no longer met the
		// fill it bordered. One number now corrects the whole design.
		let r = rect(0.0, 0.0, 400.0, 400.0);
		let encode = |comp: f64| {
			let mut d = Design::new("FILLONLY");
			d.push(Shape::fill(vec![r.clone()], [0xEC, 0x00, 0x00]));
			d.settings.pull_compensation = comp;
			crate::pes_bytes(&d.to_pattern().unwrap()).unwrap()
		};
		assert_ne!(encode(0.0), encode(20.0), "a fill must now respond to compensation");

		// and it grows by the amount asked for, on the TOTAL width, which is
		// what makes the number mean the same thing as it does for satin.
		let extent = |comp: f64| {
			let mut d = Design::new("FILLONLY");
			d.push(Shape::fill(vec![r.clone()], [0xEC, 0x00, 0x00]));
			d.settings.pull_compensation = comp;
			d.to_pattern().unwrap().bounds().unwrap().width() as f64
		};
		let (e0, e2) = (extent(0.0), extent(20.0));
		assert!((e2 - e0 - 20.0).abs() <= 1.0, "gained {} units, wanted 20", e2 - e0);

		// Control: zero must still change nothing at all, so the assertions
		// above are not passing because every export differs from every other.
		assert_eq!(encode(0.0), encode(0.0));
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
