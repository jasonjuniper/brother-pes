//! Stitch generation: running stitch, satin column, tatami fill, underlay.
//!
//! Everything here works in 0.1 mm units as `f64`, and converts to the integer
//! grid only at the boundary. Defaults suit ordinary garment work on a domestic
//! Brother machine; they are conservative rather than fast.
//!
//! This module takes **polylines**, not paths. An editor that already owns its
//! own curve maths (Graphite's `bezier-rs`, say) flattens once and hands the
//! result over, rather than this crate carrying a second curve implementation.

/// A point in 0.1 mm units, before quantisation.
pub type Pt = (f64, f64);

/// 2.5 mm.
pub const RUN_STITCH_LEN: f64 = 25.0;
/// 0.4 mm between zigzag penetrations.
pub const SATIN_DENSITY: f64 = 4.0;
/// 0.3 mm between fill rows.
///
/// Measured against two commercially digitised Brother files, whose plain
/// fills sit around 0.20-0.26 mm -- against this digitiser's previous 0.4 mm.
///
/// Two instruments agree on that, which is the only reason to believe it:
/// thread laid per covered area per colour block, and a geometric read that
/// projects a block onto the perpendicular of its own stitch direction and
/// measures the gaps between rows. Both are validated against this crate's
/// own known settings, which they recover as 0.42, 0.35 and 0.28 for inputs
/// of 0.4, 0.35 and 0.3.
///
/// The range is wide ON PURPOSE. An earlier note here claimed 0.18-0.20 mm,
/// which was too tight and too confident, for two reasons found only by
/// rendering the files and looking at them:
///
///   - `JP 43134.pes` is not a Jurassic Park design. The name was read as if
///     it were; it is an unrelated blue-and-red decorative piece.
///   - Its fill is a cross-hatch GRID, two perpendicular row sets. Both
///     instruments assume one direction, so on a grid block they report
///     roughly half the true spacing. Per-block readings inside that one file
///     range 0.10 to 0.80 mm, which is the tell that no single "Brother
///     density" was ever there to copy.
///
/// So 0.3 mm is close to a mixed set of commercial values, not a measured
/// fraction of one. Do not restate it as a precise target.
///
/// This does not go all the way to 0.2 mm, and the reason is the format, not
/// taste: PEC addresses its stitch list with a u16, so a design cannot exceed
/// 65,535 bytes of stitches. Brother's JP spends 54,850 of that at 0.20 mm,
/// affordable because it covers 80% of its bounding box. A full-bleed design
/// covering 100% needs 84,524 bytes at the same density and cannot be written
/// at all. 0.3 mm closes about half the gap and keeps a fill-heavy 100 mm
/// design inside the ceiling, at 58,068 bytes.
///
/// Denser is one setting away for a smaller or less-covered design. Nothing
/// here has been sewn, so this is the value that matches the reference files
/// most closely without risking a file the machine cannot read -- not a value
/// proven on fabric.
pub const FILL_SPACING: f64 = 3.0;
/// 3.0 mm.
pub const FILL_STITCH_LEN: f64 = 30.0;
/// 0.6 mm. Below this the machine deflects the needle rather than sewing.
pub const MIN_STITCH: f64 = 6.0;
/// 0.8 mm.
pub const UNDERLAY_INSET: f64 = 8.0;

/// Default pull compensation: 0.2 mm added to a satin column's total width.
///
/// This is the figure commercial digitising software ships for stabilised
/// woven fabric, and the reason it is not zero is that zero is not neutral --
/// an uncompensated column sews out narrower than it was drawn, every time.
/// Knits and anything unstabilised pull harder and want more.
pub const PULL_COMPENSATION: f64 = 2.0;

#[inline]
fn dist(a: Pt, b: Pt) -> f64 {
	(b.0 - a.0).hypot(b.1 - a.1)
}

/// Quantise to the integer 0.1 mm grid the file format stores.
pub fn quantise(pts: &[Pt]) -> Vec<(i32, i32)> {
	pts.iter().map(|p| (p.0.round() as i32, p.1.round() as i32)).collect()
}

// ------------------------------------------------------------------ running

/// Remove penetrations closer together than `minimum`, keeping the last point.
///
/// Very short stitches are the main cause of thread breaks and needle
/// deflection; commercial software filters them and so do we.
pub fn drop_short(pts: &[Pt], minimum: f64) -> Vec<Pt> {
	if pts.len() < 2 {
		return pts.to_vec();
	}
	let mut out = vec![pts[0]];
	for &p in &pts[1..pts.len() - 1] {
		if dist(p, *out.last().unwrap()) >= minimum {
			out.push(p);
		}
	}
	let last = *pts.last().unwrap();
	if last != *out.last().unwrap() {
		if dist(last, *out.last().unwrap()) < minimum && out.len() > 1 {
			*out.last_mut().unwrap() = last;
		} else {
			out.push(last);
		}
	}
	out
}

/// Walk a polyline emitting a point every `step` units.
///
/// Corners are preserved: a vertex is emitted whenever the direction changes
/// sharply, because dropping corners is what makes a machine-digitised outline
/// look soft.
pub fn resample(pts: &[Pt], step: f64) -> Vec<Pt> {
	if pts.len() < 2 || step <= 0.0 {
		return pts.to_vec();
	}
	let mut out = vec![pts[0]];
	let mut carry = 0.0f64;
	for i in 0..pts.len() - 1 {
		let (ax, ay) = pts[i];
		let (bx, by) = pts[i + 1];
		let seg = (bx - ax).hypot(by - ay);
		if seg < 1e-12 {
			continue;
		}
		let mut t = step - carry;
		while t <= seg {
			out.push((ax + (bx - ax) * t / seg, ay + (by - ay) * t / seg));
			t += step;
		}
		carry = (carry + seg) % step;
		if i + 2 < pts.len() {
			let (cx, cy) = pts[i + 2];
			let v1 = (bx - ax, by - ay);
			let v2 = (cx - bx, cy - by);
			let n1 = v1.0.hypot(v1.1);
			let n2 = v2.0.hypot(v2.1);
			if n1 > 1e-9 && n2 > 1e-9 {
				let cosang = (v1.0 * v2.0 + v1.1 * v2.1) / (n1 * n2);
				if cosang < 0.85 && *out.last().unwrap() != (bx, by) {
					out.push((bx, by));
					carry = 0.0;
				}
			}
		}
	}
	let last = *pts.last().unwrap();
	if *out.last().unwrap() != last {
		out.push(last);
	}
	out
}

/// A plain running stitch along a polyline.
pub fn running_stitch(points: &[Pt], length: f64) -> Vec<Pt> {
	drop_short(&resample(points, length), MIN_STITCH)
}

/// Bean / triple stitch: each span sewn forward, back, forward.
pub fn triple_stitch(points: &[Pt], length: f64) -> Vec<Pt> {
	let pts = running_stitch(points, length);
	if pts.len() < 2 {
		return pts;
	}
	let mut out = Vec::with_capacity(pts.len() * 4);
	for w in pts.windows(2) {
		out.extend_from_slice(&[w[0], w[1], w[0], w[1]]);
	}
	out.push(*pts.last().unwrap());
	out
}

// ------------------------------------------------------------------ satin

fn normals(pts: &[Pt]) -> Vec<Pt> {
	let n = pts.len();
	(0..n)
		.map(|i| {
			let (dx, dy) = if i == 0 {
				(pts[1].0 - pts[0].0, pts[1].1 - pts[0].1)
			} else if i == n - 1 {
				(pts[n - 1].0 - pts[n - 2].0, pts[n - 1].1 - pts[n - 2].1)
			} else {
				(pts[i + 1].0 - pts[i - 1].0, pts[i + 1].1 - pts[i - 1].1)
			};
			let l = dx.hypot(dy);
			let l = if l == 0.0 { 1.0 } else { l };
			(-dy / l, dx / l)
		})
		.collect()
}

/// Zigzag of constant `width` centred on a polyline.
///
/// Satin is the right stitch for lettering and borders up to roughly 10 mm
/// wide. Past that the floats are long enough to snag and a fill is correct
/// instead; callers decide, since this function will happily do the wrong
/// thing at any width.
/// The width a satin column is actually sewn at.
///
/// Satin pulls the fabric in along the stitch axis, so a column sews out
/// narrower than it was drawn. Compensation adds that loss back. It is an
/// absolute amount added to the **total** width, half landing on each side,
/// which is how the figure is quoted in the trade and the only form that
/// composes with hoop arithmetic -- a percentage would widen a 1 mm detail
/// by nothing and a 9 mm bar by a lot, when the pull is about the same.
///
/// `max` is the snag limit. Compensation is clamped to it rather than being
/// allowed to push a column past it, and it is deliberately applied *after*
/// the decision of satin-versus-running-stitch has been made on the drawn
/// width: compensation should change how wide a column sews, never whether
/// it is a column at all.
///
/// Negative compensation is ignored. Narrowing is a real request on a few
/// materials, but it cannot be served by this parameter without a column
/// being able to turn itself inside out.
pub fn compensated_width(drawn: f64, compensation: f64, max: f64) -> f64 {
	(drawn + compensation.max(0.0)).min(max)
}

pub fn satin_column(points: &[Pt], width: f64, density: f64) -> Vec<Pt> {
	let pts = resample(points, density.max(1.0));
	if pts.len() < 2 {
		return Vec::new();
	}
	let half = width / 2.0;
	let nrm = normals(&pts);
	pts.iter()
		.zip(nrm.iter())
		.enumerate()
		.map(|(i, (p, nv))| {
			let off = if i % 2 == 0 { half } else { -half };
			(p.0 + nv.0 * off, p.1 + nv.1 * off)
		})
		.collect()
}

// ------------------------------------------------------------------ fill

#[inline]
fn rot(p: Pt, ca: f64, sa: f64) -> Pt {
	(p.0 * ca + p.1 * sa, -p.0 * sa + p.1 * ca)
}

#[inline]
fn unrot(p: Pt, ca: f64, sa: f64) -> Pt {
	(p.0 * ca - p.1 * sa, p.0 * sa + p.1 * ca)
}

/// x-intervals inside the polygon at height `y`, by the even-odd rule.
fn scanline_spans(rings: &[Vec<Pt>], y: f64) -> Vec<(f64, f64)> {
	let mut xs: Vec<f64> = Vec::new();
	for ring in rings {
		for i in 0..ring.len().saturating_sub(1) {
			let (x1, y1) = ring[i];
			let (x2, y2) = ring[i + 1];
			if y1 == y2 {
				continue;
			}
			if (y1 <= y && y < y2) || (y2 <= y && y < y1) {
				xs.push(x1 + (y - y1) * (x2 - x1) / (y2 - y1));
			}
		}
	}
	xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal));
	xs.chunks_exact(2).map(|c| (c[0], c[1])).collect()
}

/// Points along one fill row, phase-shifted so rows stagger.
fn row_points(a: f64, b: f64, y: f64, stitch_len: f64, phase: f64, x_origin: f64) -> Vec<Pt> {
	let mut pts = vec![(a, y)];
	if b >= a {
		let k = ((a - x_origin - phase) / stitch_len).ceil();
		let mut x = x_origin + phase + k * stitch_len;
		while x < b {
			if x - pts.last().unwrap().0 >= MIN_STITCH {
				pts.push((x, y));
			}
			x += stitch_len;
		}
	} else {
		let k = ((a - x_origin - phase) / stitch_len).floor();
		let mut x = x_origin + phase + k * stitch_len;
		while x > b {
			if pts.last().unwrap().0 - x >= MIN_STITCH {
				pts.push((x, y));
			}
			x -= stitch_len;
		}
	}
	if (b - pts.last().unwrap().0).abs() >= MIN_STITCH || pts.len() == 1 {
		pts.push((b, y));
	} else {
		*pts.last_mut().unwrap() = (b, y);
	}
	pts
}

/// Tatami (parallel row) fill of a polygon with holes.
///
/// `rings` is a list of closed point lists; the even-odd rule decides what is
/// inside, so holes are simply extra rings. `stagger` offsets the penetrations
/// row to row so they do not line up into visible channels -- that artefact is
/// the usual giveaway of a naive fill.
pub fn tatami_fill(rings: &[Vec<Pt>], angle_degrees: f64, spacing: f64, stitch_len: f64, stagger: usize) -> Vec<Pt> {
	if rings.is_empty() || spacing <= 0.0 {
		return Vec::new();
	}
	let ang = angle_degrees.to_radians();
	let (ca, sa) = (ang.cos(), ang.sin());
	let rotated: Vec<Vec<Pt>> = rings.iter().map(|r| r.iter().map(|&p| rot(p, ca, sa)).collect()).collect();

	let mut ys: Vec<f64> = Vec::new();
	let mut xs: Vec<f64> = Vec::new();
	for r in &rotated {
		for p in r {
			xs.push(p.0);
			ys.push(p.1);
		}
	}
	if ys.is_empty() {
		return Vec::new();
	}
	let y0 = ys.iter().cloned().fold(f64::INFINITY, f64::min);
	let y1 = ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
	let x0 = xs.iter().cloned().fold(f64::INFINITY, f64::min);

	let stagger = stagger.max(1);
	let mut out: Vec<Pt> = Vec::new();
	let mut flip = false;
	let mut y = y0 + spacing / 2.0;
	let mut row_i = 0usize;
	while y <= y1 {
		let spans = scanline_spans(&rotated, y);
		if !spans.is_empty() {
			let mut ordered = spans.clone();
			if flip {
				ordered.reverse();
			}
			for (sx, ex) in ordered {
				if ex - sx < MIN_STITCH {
					continue;
				}
				let (a, b) = if flip { (ex, sx) } else { (sx, ex) };
				// stagger the phase so penetrations do not align between rows
				let phase = (row_i % stagger) as f64 * (stitch_len / stagger as f64);
				for p in row_points(a, b, y, stitch_len, phase, x0) {
					out.push(unrot(p, ca, sa));
				}
			}
			flip = !flip;
		}
		y += spacing;
		row_i += 1;
	}
	// The serpentine turn at each row end, and the staggered phase grid, both
	// produce penetrations closer together than the machine likes.
	drop_short(&out, MIN_STITCH)
}

// ------------------------------------------------------------------ underlay

/// Crude inward offset: move each vertex along its angle bisector by `inset`.
///
/// Note what `inset` means here. The vertex moves `inset` ALONG THE BISECTOR,
/// so the perpendicular distance from the edges at a corner of interior angle
/// `theta` is `inset * sin(theta / 2)` -- at a right angle, `inset / sqrt(2)`.
/// The full `inset` is reached only along straight runs, so treat it as an
/// upper bound. Scaling by `1 / sin(theta / 2)` would hold the perpendicular
/// distance exactly, but it diverges at sharp corners and would fling the
/// offset vertex far outside the shape, which is worse than under-insetting.
///
/// Adequate for convex-ish rings. Deeply concave rings can self-intersect under
/// this method; a production tool needs a real polygon offset with a miter
/// limit.
fn shrink_ring(ring: &[Pt], inset: f64) -> Vec<Pt> {
	let closed = ring.len() >= 2 && ring[0] == *ring.last().unwrap();
	let n = if closed { ring.len() - 1 } else { ring.len() };
	if n < 3 {
		return ring.to_vec();
	}
	let mut area = 0.0;
	for i in 0..n {
		let (x1, y1) = ring[i];
		let (x2, y2) = ring[(i + 1) % n];
		area += x1 * y2 - x2 * y1;
	}
	let sign = if area > 0.0 { 1.0 } else { -1.0 };
	let mut out: Vec<Pt> = Vec::with_capacity(n + 1);
	for i in 0..n {
		let (px, py) = ring[(i + n - 1) % n];
		let (cx, cy) = ring[i];
		let (nx, ny) = ring[(i + 1) % n];
		let v1 = (cx - px, cy - py);
		let v2 = (nx - cx, ny - cy);
		let l1 = v1.0.hypot(v1.1).max(1e-12);
		let l2 = v2.0.hypot(v2.1).max(1e-12);
		let n1 = (-v1.1 / l1, v1.0 / l1);
		let n2 = (-v2.1 / l2, v2.0 / l2);
		let (bx, by) = (n1.0 + n2.0, n1.1 + n2.1);
		let bl = bx.hypot(by);
		if bl < 1e-9 {
			continue;
		}
		// PLUS, not minus. n = (-dy, dx)/l is the INWARD normal for a ring
		// whose shoelace area is positive in these screen coordinates, and
		// `sign` flips it for the other winding. Subtracting pushes the
		// underlay OUTSIDE the shape it is meant to stabilise -- which is
		// invisible in a stitch count and obvious on fabric.
		out.push((cx + sign * inset * bx / bl, cy + sign * inset * by / bl));
	}
	if !out.is_empty() {
		out.push(out[0]);
	}
	out
}

/// A single running stitch inside each ring, to stabilise before filling.
///
/// Underlay is what stops a fill sinking into knitwear. This is the simplest
/// useful form; a production digitiser would also offer edge-walk and zigzag.
/// Signed doubled area. Sign is the winding; magnitude is twice the area.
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

/// Crossing-number test. A point exactly on the boundary may answer either way,
/// which is why this is only ever asked about a vertex of a DIFFERENT ring.
fn point_in_ring(p: Pt, ring: &[Pt]) -> bool {
	let n = ring.len();
	if n < 3 {
		return false;
	}
	let mut inside = false;
	let mut j = n - 1;
	for i in 0..n {
		let (xi, yi) = ring[i];
		let (xj, yj) = ring[j];
		if (yi > p.1) != (yj > p.1) {
			let t = (p.1 - yi) / (yj - yi);
			if p.0 < xi + t * (xj - xi) {
				inside = !inside;
			}
		}
		j = i;
	}
	inside
}

/// How many other rings each ring sits inside.
///
/// Winding cannot answer this. These rings come from an SVG, and under
/// `fill-rule: evenodd` -- which is what `Shape::Fill` documents -- a hole may
/// be wound the SAME way as the ring enclosing it and still be a hole. Reading
/// the shoelace sign would then call it an island and grow it, punching the
/// hole wider instead of narrower.
fn nesting_depths(rings: &[Vec<Pt>]) -> Vec<usize> {
	let mut depths = vec![0usize; rings.len()];
	for (i, ring) in rings.iter().enumerate() {
		let Some(&probe) = ring.first() else { continue };
		for (j, other) in rings.iter().enumerate() {
			if i != j && point_in_ring(probe, other) {
				depths[i] += 1;
			}
		}
	}
	depths
}

/// Did the offset do what was asked, and nothing worse?
///
/// The bisector offset distorts at sharp corners and can cross a ring over
/// itself on a deeply concave shape. There is no cheap exact test for that, so
/// this asks the question that a failure almost always answers wrongly: did the
/// enclosed area move in the direction requested, and did the winding survive?
/// A ring that inverted, collapsed, or shrank when it was told to grow has
/// gone wrong in some way, whatever the way was.
fn offset_is_sane(before: &[Pt], after: &[Pt], growing: bool) -> bool {
	if after.len() < 4 {
		return false;
	}
	let a0 = ring_area2(before);
	let a1 = ring_area2(after);
	if a0 == 0.0 || a1 == 0.0 {
		return false;
	}
	if a0.signum() != a1.signum() {
		return false; // turned inside out
	}
	if growing { a1.abs() > a0.abs() } else { a1.abs() < a0.abs() }
}

/// How far a mitred corner may reach, as a multiple of the offset distance.
///
/// SVG's default is 4 and that is the right order here. A corner sharper than
/// this is bevelled instead: two points, each on its own offset edge. The spike
/// a limitless mitre produces at a near-zero angle is unbounded, and on fabric
/// it is a single stitch flung outside the shape.
const MITRE_LIMIT: f64 = 4.0;

/// True perpendicular offset of a closed ring. Positive expands, negative
/// contracts, both measured from the ring's own interior as its winding gives
/// it.
///
/// Each EDGE is moved `distance` along its own outward normal and adjacent
/// offset edges are intersected to find the new vertex, so the perpendicular
/// distance is exactly `distance` everywhere -- which is the whole point, and
/// what `shrink_ring` does not do. That one moves each vertex `distance` along
/// its bisector, leaving the edge only `distance * sin(theta / 2)` away: on a
/// square, 0.707 of what was asked, on a many-sided disc nearly all of it.
/// Fine for an underlay inset, where the figure is already an upper bound and
/// under-insetting is harmless. Useless for pull compensation, where the number
/// has to mean the same thing on every shape and has to agree with the satin
/// compensation applied beside it.
fn offset_ring(ring: &[Pt], distance: f64, mitre_limit: f64) -> Vec<Pt> {
	let closed = ring.len() >= 2 && ring[0] == *ring.last().unwrap();
	let n = if closed { ring.len() - 1 } else { ring.len() };
	if n < 3 {
		return ring.to_vec();
	}
	let area = ring_area2(&ring[..n]);
	if area == 0.0 {
		return ring.to_vec();
	}
	// For a ring whose shoelace area is positive in these screen coordinates,
	// (-dy, dx)/l points INWARD -- the same fact shrink_ring relies on -- so
	// the outward normal is its negation, flipped again for the other winding.
	let sign = -area.signum();
	let outward = |a: Pt, b: Pt| -> Option<Pt> {
		let (dx, dy) = (b.0 - a.0, b.1 - a.1);
		let l = dx.hypot(dy);
		if l < 1e-12 {
			return None;
		}
		Some((sign * -dy / l, sign * dx / l))
	};

	let mut out: Vec<Pt> = Vec::with_capacity(n + 2);
	for i in 0..n {
		let prev = ring[(i + n - 1) % n];
		let cur = ring[i];
		let next = ring[(i + 1) % n];
		let (Some(n1), Some(n2)) = (outward(prev, cur), outward(cur, next)) else {
			continue;
		};
		let (sx, sy) = (n1.0 + n2.0, n1.1 + n2.1);
		let len2 = sx * sx + sy * sy;
		if len2 < 1e-18 {
			// The edges double back on themselves; there is no corner to mitre.
			continue;
		}
		// The two offset lines meet on the bisector at 2 * distance / |n1+n2|,
		// so the mitre reaches 2 / |n1+n2| times the distance asked for.
		let ratio = 2.0 / len2.sqrt();
		if ratio > mitre_limit {
			// Bevel: one point per offset edge. Both are exactly `distance`
			// from their own edge, so the perpendicular promise still holds.
			out.push((cur.0 + n1.0 * distance, cur.1 + n1.1 * distance));
			out.push((cur.0 + n2.0 * distance, cur.1 + n2.1 * distance));
		} else {
			let k = 2.0 * distance / len2;
			out.push((cur.0 + sx * k, cur.1 + sy * k));
		}
	}
	if out.len() >= 3 {
		out.push(out[0]);
	}
	out
}

/// Grow a filled region so the SEWN result matches the DRAWN one.
///
/// Thread under tension draws the fabric in from both sides, so a fill sews
/// narrower than it was drawn. The correction is to move the boundary outward
/// before stitching.
///
/// `compensation` is the same number `compensated_width` takes and means the
/// same thing -- the total width gained -- so each boundary moves by HALF of
/// it. That is deliberate: one number compensates a whole design, and a satin
/// border keeps meeting the fill it borders. A fill corrected by the full
/// amount per side would gain twice what the satin beside it gained.
///
/// A hole is moved the other way, toward its own interior, because shrinking a
/// hole and growing an island are the same request: push the boundary away from
/// the thread. Nesting decides which, not winding -- see `nesting_depths`.
///
/// Each ring is checked afterwards and **reverted on its own** if the offset
/// went wrong, so one bad ring costs its own correction rather than the shape.
/// Reverting is the right failure: an uncompensated fill sews slightly narrow,
/// where a ring that crossed over itself sews as garbage.
///
/// Negative compensation is ignored, as it is for satin.
pub fn compensate_rings(rings: &[Vec<Pt>], compensation: f64) -> Vec<Vec<Pt>> {
	let amount = compensation.max(0.0) / 2.0;
	if amount <= 0.0 {
		return rings.to_vec();
	}
	let depths = nesting_depths(rings);
	rings
		.iter()
		.zip(depths)
		.map(|(ring, depth)| {
			let growing = depth % 2 == 0;
			// offset_ring is positive-outward, so a hole takes the negative.
			let moved = offset_ring(ring, if growing { amount } else { -amount }, MITRE_LIMIT);
			if offset_is_sane(ring, &moved, growing) { moved } else { ring.clone() }
		})
		.collect()
}

pub fn centre_walk_underlay(rings: &[Vec<Pt>], inset: f64, length: f64) -> Vec<Pt> {
	let mut out = Vec::new();
	for ring in rings {
		if ring.len() < 3 {
			continue;
		}
		let shrunk = shrink_ring(ring, inset);
		if shrunk.len() >= 2 {
			out.extend(running_stitch(&shrunk, length));
		}
	}
	out
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
	use super::*;

	fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Pt> {
		vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)]
	}

	fn disc(cx: f64, cy: f64, r: f64, n: usize) -> Vec<Pt> {
		let mut v: Vec<Pt> = (0..n)
			.map(|i| {
				let a = std::f64::consts::TAU * (i as f64) / (n as f64);
				(cx + r * a.cos(), cy + r * a.sin())
			})
			.collect();
		v.push(v[0]);
		v
	}

	fn area_of(ring: &[Pt]) -> f64 {
		ring_area2(ring).abs() / 2.0
	}

	/// The two implementations must agree, and nothing else checks that.
	///
	/// `examples/fixture.rs` cross-checks Rust against Python at the FORMAT
	/// layer by feeding both an explicit point list, which deliberately skips
	/// the digitisers. So a digitiser that disagreed would not be caught -- and
	/// one did: the Python front end defaulted fill_angle to 45 while this
	/// crate defaulted it to 0, for the whole life of both, invisibly.
	///
	/// These numbers are the Python `compensate_rings` output for this fixture,
	/// recorded to nine places. `tests/test_roundtrip.py` asserts the same
	/// list, so if either side moves, its own suite fails.
	#[test]
	fn compensation_agrees_with_the_python_implementation() {
		let sq = vec![(0.0, 0.0), (400.0, 0.0), (400.0, 400.0), (0.0, 400.0), (0.0, 0.0)];
		let hole = vec![(100.0, 100.0), (300.0, 100.0), (300.0, 300.0), (100.0, 300.0), (100.0, 100.0)];
		let out = compensate_rings(&[sq, hole], 10.0);
		let want: [&[Pt]; 2] = [
			&[(-5.0, -5.0), (405.0, -5.0), (405.0, 405.0), (-5.0, 405.0), (-5.0, -5.0)],
			&[(105.0, 105.0), (295.0, 105.0), (295.0, 295.0), (105.0, 295.0), (105.0, 105.0)],
		];
		assert_eq!(out.len(), want.len());
		for (i, (got, exp)) in out.iter().zip(want.iter()).enumerate() {
			assert_eq!(got.len(), exp.len(), "ring {i} has {} points, Python gave {}", got.len(), exp.len());
			for (j, (g, e)) in got.iter().zip(exp.iter()).enumerate() {
				assert!(
					(g.0 - e.0).abs() < 1e-9 && (g.1 - e.1).abs() < 1e-9,
					"ring {i} point {j}: Rust {g:?}, Python {e:?}"
				);
			}
		}
	}

	#[test]
	fn compensation_grows_a_plain_fill_by_half_on_each_side() {
		// 20 x 20 drawn, 1.0 compensation -> 0.5 each side -> 21 x 21 sewn.
		let r = vec![rect(0.0, 0.0, 200.0, 200.0)];
		let out = compensate_rings(&r, 10.0);
		let xs: Vec<f64> = out[0].iter().map(|p| p.0).collect();
		let w = xs.iter().cloned().fold(f64::MIN, f64::max) - xs.iter().cloned().fold(f64::MAX, f64::min);
		// Half the compensation on each side, so the total gains all of it.
		assert!((w - 210.0).abs() < 1e-6, "width {w}, wanted 210");
	}

	#[test]
	fn a_hole_is_made_smaller_not_larger() {
		// This is the one that winding would get wrong. Both rings are wound
		// the SAME way, which fill-rule:evenodd permits, so the shoelace sign
		// says "island" for both and would punch the hole wider.
		let outer = disc(0.0, 0.0, 200.0, 64);
		let hole = disc(0.0, 0.0, 80.0, 64);
		assert_eq!(
			ring_area2(&outer).signum(),
			ring_area2(&hole).signum(),
			"the fixture must have both rings wound alike or it tests nothing"
		);
		let before = (area_of(&outer), area_of(&hole));
		let out = compensate_rings(&[outer, hole], 10.0);
		let after = (area_of(&out[0]), area_of(&out[1]));
		assert!(after.0 > before.0, "the outer ring should have grown");
		assert!(after.1 < before.1, "the HOLE should have shrunk, not grown");
	}

	#[test]
	fn nesting_is_what_decides_and_not_winding() {
		let outer = disc(0.0, 0.0, 200.0, 48);
		let mut hole = disc(0.0, 0.0, 80.0, 48);
		// Reverse the hole so the two windings now DISAGREE. The answer must
		// not change: it is still a hole, and must still shrink.
		hole.reverse();
		assert_ne!(ring_area2(&outer).signum(), ring_area2(&hole).signum());
		let before = area_of(&hole);
		let out = compensate_rings(&[outer, hole], 10.0);
		assert!(area_of(&out[1]) < before, "winding changed the verdict; it must not");
	}

	#[test]
	fn an_island_inside_a_hole_grows_again() {
		// depth 0 grow, depth 1 shrink, depth 2 grow. Three levels is the
		// shallowest nesting that can tell parity from "outer vs the rest".
		let a = disc(0.0, 0.0, 300.0, 48);
		let b = disc(0.0, 0.0, 200.0, 48);
		let c = disc(0.0, 0.0, 100.0, 48);
		let before = [area_of(&a), area_of(&b), area_of(&c)];
		let out = compensate_rings(&[a, b, c], 10.0);
		assert!(area_of(&out[0]) > before[0], "outer must grow");
		assert!(area_of(&out[1]) < before[1], "hole must shrink");
		assert!(area_of(&out[2]) > before[2], "island inside the hole must grow again");
	}

	#[test]
	fn zero_and_negative_compensation_change_nothing() {
		let r = vec![rect(0.0, 0.0, 200.0, 200.0), disc(100.0, 100.0, 40.0, 32)];
		assert_eq!(compensate_rings(&r, 0.0), r);
		assert_eq!(compensate_rings(&r, -50.0), r, "negative must be ignored, as it is for satin");
	}

	#[test]
	fn a_hole_too_small_to_shrink_is_reverted_rather_than_inverted() {
		// This is where an offset really does go wrong. A 0.4 mm hole told to
		// close up by 2.5 mm a side passes straight through zero and comes out
		// inside out. The guard must hand back the original ring.
		let outer = rect(0.0, 0.0, 400.0, 400.0);
		let tiny = disc(200.0, 200.0, 2.0, 16);
		let out = compensate_rings(&[outer, tiny.clone()], 50.0);
		assert_eq!(out[1], tiny, "an inverted hole must revert, not ship");

		// The control: the SAME hole with an amount it can absorb does move,
		// so the assertion above is not passing because nothing ever happens.
		let outer2 = rect(0.0, 0.0, 400.0, 400.0);
		let ok = compensate_rings(&[outer2, tiny.clone()], 1.0);
		assert_ne!(ok[1], tiny, "a hole that CAN shrink must still be shrunk");
		assert!(area_of(&ok[1]) < area_of(&tiny));
	}

	#[test]
	fn a_sharp_corner_is_bevelled_instead_of_spiked() {
		// A triangle with a 10-degree corner at the origin. An unlimited mitre
		// flings that vertex 2/|n1+n2| -- about 11x the offset distance -- away
		// from the shape. The limit must bevel it into two points instead.
		let b = (10.0f64).to_radians();
		let spike = vec![(0.0, 0.0), (400.0, 0.0), (400.0 * b.cos(), 400.0 * b.sin()), (0.0, 0.0)];

		// How far the offset ran from the shape: for each new point, the
		// distance to the NEAREST original vertex. A correct offset keeps
		// every point within distance * limit of the outline it came from.
		let reach = |out: &Vec<Pt>| -> f64 {
			out.iter()
				.map(|q| spike.iter().map(|v| (q.0 - v.0).hypot(q.1 - v.1)).fold(f64::MAX, f64::min))
				.fold(0.0f64, f64::max)
		};

		let limited = reach(&offset_ring(&spike[..], 10.0, MITRE_LIMIT));
		assert!(limited <= 10.0 * MITRE_LIMIT + 1e-6, "a vertex reached {limited}, past the mitre limit");

		// Control: the same corner with no practical limit DOES spike, so the
		// assertion above is measuring the limit and not the geometry.
		let unlimited = reach(&offset_ring(&spike[..], 10.0, 1.0e9));
		assert!(
			unlimited > 10.0 * MITRE_LIMIT,
			"the control did not spike ({unlimited}); this test proves nothing"
		);
	}

	#[test]
	fn the_offset_distance_is_perpendicular_on_every_shape() {
		// The property that makes the setting mean anything: a square, a
		// hexagon and a disc must all gain the SAME perpendicular amount.
		// The bisector method gives 0.707, 0.866 and ~1.0 respectively.
		let d = 10.0;
		let sq = offset_ring(&rect(0.0, 0.0, 400.0, 400.0), d, MITRE_LIMIT);
		let xs: Vec<f64> = sq.iter().map(|p| p.0).collect();
		let grew = (xs.iter().cloned().fold(f64::MIN, f64::max) - xs.iter().cloned().fold(f64::MAX, f64::min) - 400.0) / 2.0;
		assert!((grew - d).abs() < 1e-6, "square gained {grew} a side, wanted {d}");

		for sides in [6usize, 12, 64] {
			let r = 200.0;
			let poly = disc(0.0, 0.0, r, sides);
			let out = offset_ring(&poly, d, MITRE_LIMIT);
			// Perpendicular distance from the centre to an edge midpoint.
			let apo_before = {
				let m = ((poly[0].0 + poly[1].0) / 2.0, (poly[0].1 + poly[1].1) / 2.0);
				m.0.hypot(m.1)
			};
			let apo_after = {
				let m = ((out[0].0 + out[1].0) / 2.0, (out[0].1 + out[1].1) / 2.0);
				m.0.hypot(m.1)
			};
			let g = apo_after - apo_before;
			assert!((g - d).abs() < 1e-6, "{sides}-gon gained {g}, wanted {d}");
		}
	}

	#[test]
	fn a_degenerate_ring_is_left_alone() {
		let two = vec![vec![(0.0, 0.0), (10.0, 0.0)]];
		assert_eq!(compensate_rings(&two, 10.0), two);
		let empty: Vec<Vec<Pt>> = vec![];
		assert_eq!(compensate_rings(&empty, 10.0), empty);
	}

	#[test]
	fn compensation_matches_satin_for_the_same_number() {
		// The promise that makes one setting legitimate: a satin column and a
		// fill given the same compensation both gain it on their TOTAL width.
		let drawn = 200.0;
		let satin = compensated_width(drawn, 10.0, 1000.0);
		let out = compensate_rings(&[rect(0.0, 0.0, drawn, drawn)], 10.0);
		let xs: Vec<f64> = out[0].iter().map(|p| p.0).collect();
		let fill = xs.iter().cloned().fold(f64::MIN, f64::max) - xs.iter().cloned().fold(f64::MAX, f64::min);
		assert!((satin - fill).abs() < 1e-6, "satin {satin}, fill {fill} -- they must agree");
	}

	#[test]
	fn compensated_width_adds_the_whole_amount_to_the_total() {
		// 4 mm drawn, 0.2 mm compensation -> 4.2 mm sewn, 0.1 mm each side.
		assert_eq!(compensated_width(40.0, 2.0, 100.0), 42.0);
		assert_eq!(compensated_width(40.0, 0.0, 100.0), 40.0);
	}

	#[test]
	fn compensated_width_is_clamped_to_the_snag_limit() {
		// Widening must not push a column past the length of float that snags.
		assert_eq!(compensated_width(99.0, 20.0, 100.0), 100.0);
	}

	#[test]
	fn compensated_width_ignores_a_negative_request() {
		// Narrowing cannot be served here without a column being able to
		// invert, so a negative is dropped rather than honoured.
		assert_eq!(compensated_width(40.0, -10.0, 100.0), 40.0);
		assert_eq!(compensated_width(40.0, -1000.0, 100.0), 40.0);
	}

	#[test]
	fn resample_hits_the_requested_spacing() {
		let line = vec![(0.0, 0.0), (1000.0, 0.0)];
		let out = resample(&line, 25.0);
		assert!(out.len() >= 40);
		for w in out.windows(2) {
			assert!(dist(w[0], w[1]) <= 25.0 + 1e-6);
		}
		assert_eq!(*out.last().unwrap(), (1000.0, 0.0), "endpoint preserved");
	}

	#[test]
	fn resample_keeps_sharp_corners() {
		// a right angle must survive
		let path = vec![(0.0, 0.0), (100.0, 0.0), (100.0, 100.0)];
		let out = resample(&path, 30.0);
		assert!(out.iter().any(|p| (p.0 - 100.0).abs() < 1e-6 && p.1.abs() < 1e-6), "the corner vertex should be emitted");
	}

	#[test]
	fn drop_short_removes_tiny_stitches() {
		let pts = vec![(0.0, 0.0), (0.5, 0.0), (1.0, 0.0), (100.0, 0.0)];
		let out = drop_short(&pts, MIN_STITCH);
		for w in out.windows(2) {
			assert!(dist(w[0], w[1]) >= MIN_STITCH - 1e-9, "{:?}", w);
		}
		assert_eq!(*out.last().unwrap(), (100.0, 0.0));
	}

	#[test]
	fn running_stitch_never_exceeds_its_length() {
		let path = vec![(0.0, 0.0), (500.0, 300.0), (900.0, 0.0)];
		let out = running_stitch(&path, RUN_STITCH_LEN);
		for w in out.windows(2) {
			assert!(dist(w[0], w[1]) <= RUN_STITCH_LEN + 1e-6);
		}
	}

	#[test]
	fn satin_alternates_across_the_path() {
		let path = vec![(0.0, 0.0), (200.0, 0.0)];
		let out = satin_column(&path, 20.0, SATIN_DENSITY);
		assert!(out.len() > 10);
		// on a horizontal path the zigzag must straddle y = 0
		assert!(out.iter().any(|p| p.1 > 9.0));
		assert!(out.iter().any(|p| p.1 < -9.0));
	}

	#[test]
	fn tatami_fills_only_inside_the_shape() {
		let rings = vec![rect(0.0, 0.0, 400.0, 300.0)];
		let out = tatami_fill(&rings, 0.0, FILL_SPACING, FILL_STITCH_LEN, 4);
		assert!(!out.is_empty());
		for p in &out {
			assert!(p.0 >= -1e-6 && p.0 <= 400.0 + 1e-6, "x out of shape: {p:?}");
			assert!(p.1 >= -1e-6 && p.1 <= 300.0 + 1e-6, "y out of shape: {p:?}");
		}
	}

	#[test]
	fn tatami_respects_a_hole() {
		// a square with a square hole; nothing may land strictly inside the hole
		let rings = vec![rect(0.0, 0.0, 400.0, 400.0), rect(150.0, 150.0, 250.0, 250.0)];
		let out = tatami_fill(&rings, 0.0, FILL_SPACING, FILL_STITCH_LEN, 4);
		assert!(!out.is_empty());
		let inside_hole = out.iter().filter(|p| p.0 > 155.0 && p.0 < 245.0 && p.1 > 155.0 && p.1 < 245.0).count();
		// row ends land on the hole boundary; interior penetrations must not.
		assert_eq!(inside_hole, 0, "{inside_hole} stitches fell inside the hole");
	}

	#[test]
	fn tatami_angle_changes_the_direction() {
		let rings = vec![rect(0.0, 0.0, 400.0, 400.0)];
		let a = tatami_fill(&rings, 0.0, FILL_SPACING, FILL_STITCH_LEN, 4);
		let b = tatami_fill(&rings, 90.0, FILL_SPACING, FILL_STITCH_LEN, 4);
		assert!(!a.is_empty() && !b.is_empty());
		assert_ne!(a, b, "a 90 degree turn must change the stitch path");
	}

	#[test]
	fn denser_spacing_makes_more_stitches() {
		let rings = vec![rect(0.0, 0.0, 400.0, 400.0)];
		let loose = tatami_fill(&rings, 45.0, 8.0, FILL_STITCH_LEN, 4);
		let dense = tatami_fill(&rings, 45.0, 2.0, FILL_STITCH_LEN, 4);
		assert!(dense.len() > loose.len(), "{} vs {}", dense.len(), loose.len());
	}

	#[test]
	fn underlay_sits_inside_the_ring() {
		// The whole point of underlay is to sit UNDER the fill. An offset in the
		// wrong direction puts it outside the edge: invisible in a stitch count,
		// obvious on fabric. Both windings must inset inward.
		let ring = rect(0.0, 0.0, 400.0, 400.0);
		let reversed: Vec<Pt> = ring.iter().rev().copied().collect();
		for (label, r) in [("as given", ring.clone()), ("reversed", reversed)] {
			let out = centre_walk_underlay(&[r], UNDERLAY_INSET, RUN_STITCH_LEN);
			assert!(!out.is_empty(), "{label}: no underlay produced");
			for p in &out {
				assert!(p.0 > 0.0 && p.0 < 400.0 && p.1 > 0.0 && p.1 < 400.0, "{label}: underlay escaped the shape: {p:?}");
			}
		}
	}

	#[test]
	fn underlay_corner_inset_is_the_bisector_distance() {
		// Pins the documented behaviour: a vertex moves `inset` along the
		// bisector, so at a 90-degree corner it ends up inset/sqrt(2) from each
		// edge, not `inset`. If this ever becomes a true perpendicular offset,
		// this test should change deliberately rather than by surprise.
		let out = centre_walk_underlay(&[rect(0.0, 0.0, 400.0, 400.0)], UNDERLAY_INSET, RUN_STITCH_LEN);
		let want = UNDERLAY_INSET / 2.0f64.sqrt();
		let corner = out.iter().find(|p| (p.0 - want).abs() < 1e-6 && (p.1 - want).abs() < 1e-6);
		assert!(corner.is_some(), "expected a corner at ({want:.3}, {want:.3}); got {:?}", &out[..out.len().min(4)]);
	}

	#[test]
	fn quantise_rounds_to_the_grid() {
		let pts = vec![(1.4, 2.6), (-1.4, -2.6)];
		assert_eq!(quantise(&pts), vec![(1, 3), (-1, -3)]);
	}
}
