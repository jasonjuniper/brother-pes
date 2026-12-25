//! Perceptual colour: sRGB to CIELAB, and CIEDE2000 between two Lab colours.
//!
//! Thread matching used weighted Euclidean distance in gamma-encoded sRGB,
//! which is cheap and wrong in a specific way: sRGB is not perceptually
//! uniform, so one distance means different things in different parts of the
//! space. It is reliable for saturated, well-separated colours and chooses
//! oddly between close mid-tones -- which is exactly where a thread chart is
//! dense.
//!
//! CIEDE2000 is the CIE's current difference formula, and it is notoriously
//! easy to implement subtly wrong: the mean-hue branch and the RT rotation
//! term have cases that ordinary colours never reach. The tests check this
//! against the 34 pairs Sharma, Wu and Dalal published for that purpose,
//! which reach those cases deliberately.
//!
//! Reference: G. Sharma, W. Wu, E. N. Dalal, "The CIEDE2000 color-difference
//! formula: implementation notes, supplementary test data, and mathematical
//! observations", Color Research and Application, 30(1):21-30, February 2005.
//!
//! # Why this avoids `hypot` and `powi`
//!
//! `brotherstitch` mirrors this in Python and the two are held byte-identical
//! on the same input. `f64::hypot` and `f64::powi` need not agree to the last
//! bit with `math.hypot` and `**`, and a one-ulp disagreement is enough to
//! flip a near-tie between two threads and so change the file. Every step
//! here is written in the operation order the Python uses, so the two agree
//! exactly. `nearest` additionally refuses to switch on a difference too
//! small to see, which makes the choice stable even if that ever slips.

/// What a translucent paint is assumed to sit on, when nothing says otherwise.
///
/// White, for three reasons that happen to agree: an SVG canvas is white, a
/// Graphite artboard defaults to white, and the blanks people test-sew on are
/// usually light. It is still an assumption about the GARMENT, which is why it
/// is a setting and not a constant in the compositing code -- sew onto a black
/// shirt and a faded white shape should read as dark grey, not near-white.
pub const BACKDROP: [u8; 3] = [255, 255, 255];

/// How different from the backdrop a translucent shape must be to be stitched,
/// in CIEDE2000 units.
///
/// 2.0 is about two just-noticeable differences. Below it the shape is not
/// visible against what it sits on, so stitching it spends thread, a colour
/// slot and a thread change on something that reads as the backdrop.
pub const MIN_VISIBLE_DE: f64 = 2.0;

/// A colour in CIELAB under D65, as `[L*, a*, b*]`.
pub type Lab = [f64; 3];

/// x^7, by the same multiplications the Python mirror uses.
fn pow7(x: f64) -> f64 {
	let x2 = x * x;
	let x3 = x2 * x;
	x3 * x3 * x
}

/// sRGB (0-255, gamma encoded) to CIELAB under D65.
pub fn srgb_to_lab(rgb: [u8; 3]) -> Lab {
	fn linear(c: u8) -> f64 {
		let c = c as f64 / 255.0;
		if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
	}
	let (r, g, b) = (linear(rgb[0]), linear(rgb[1]), linear(rgb[2]));

	// sRGB primaries to CIE XYZ, D65.
	let x = 0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b;
	let y = 0.212_672_9 * r + 0.715_152_2 * g + 0.072_175_0 * b;
	let z = 0.019_333_9 * r + 0.119_192_0 * g + 0.950_304_1 * b;

	// D65 white point.
	const XN: f64 = 0.950_47;
	const YN: f64 = 1.0;
	const ZN: f64 = 1.088_83;

	fn f(t: f64) -> f64 {
		const D: f64 = 6.0 / 29.0;
		if t > D * D * D { t.cbrt() } else { t / (3.0 * D * D) + 4.0 / 29.0 }
	}
	let (fx, fy, fz) = (f(x / XN), f(y / YN), f(z / ZN));
	[116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// CIEDE2000 difference between two Lab colours, with kL = kC = kH = 1.
pub fn ciede2000(p: Lab, q: Lab) -> f64 {
	let (l1, a1, b1) = (p[0], p[1], p[2]);
	let (l2, a2, b2) = (q[0], q[1], q[2]);

	let c1 = (a1 * a1 + b1 * b1).sqrt();
	let c2 = (a2 * a2 + b2 * b2).sqrt();
	let cbar = (c1 + c2) / 2.0;
	let c7 = pow7(cbar);
	let g = 0.5 * (1.0 - (c7 / (c7 + pow7(25.0))).sqrt());

	let a1p = (1.0 + g) * a1;
	let a2p = (1.0 + g) * a2;
	let c1p = (a1p * a1p + b1 * b1).sqrt();
	let c2p = (a2p * a2p + b2 * b2).sqrt();

	// A neutral colour has no hue to speak of, and the formula wants 0 rather
	// than whatever atan2(0, 0) happens to give.
	let hue = |ap: f64, bp: f64| -> f64 {
		if ap == 0.0 && bp == 0.0 {
			return 0.0;
		}
		let h = bp.atan2(ap).to_degrees();
		if h < 0.0 { h + 360.0 } else { h }
	};
	let h1p = hue(a1p, b1);
	let h2p = hue(a2p, b2);

	let dlp = l2 - l1;
	let dcp = c2p - c1p;
	let neutral = c1p * c2p == 0.0;
	let dhp = if neutral {
		0.0
	} else {
		let dh = h2p - h1p;
		if dh > 180.0 {
			dh - 360.0
		} else if dh < -180.0 {
			dh + 360.0
		} else {
			dh
		}
	};
	let dhp_cap = 2.0 * (c1p * c2p).sqrt() * (dhp.to_radians() / 2.0).sin();

	let lbp = (l1 + l2) / 2.0;
	let cbp = (c1p + c2p) / 2.0;
	// The branch most implementations get wrong: when one colour is neutral
	// the mean hue is the SUM, not the average. The neutral contributes 0, so
	// averaging would halve the other colour's real hue and rotate T and the
	// RT term to the wrong place.
	let hbp = if neutral {
		h1p + h2p
	} else {
		let s = h1p + h2p;
		if (h1p - h2p).abs() <= 180.0 {
			s / 2.0
		} else if s < 360.0 {
			(s + 360.0) / 2.0
		} else {
			(s - 360.0) / 2.0
		}
	};

	let t = 1.0 - 0.17 * (hbp - 30.0).to_radians().cos()
		+ 0.24 * (2.0 * hbp).to_radians().cos()
		+ 0.32 * (3.0 * hbp + 6.0).to_radians().cos()
		- 0.20 * (4.0 * hbp - 63.0).to_radians().cos();

	let e = (hbp - 275.0) / 25.0;
	let dtheta = 30.0 * (-(e * e)).exp();
	let cbp7 = pow7(cbp);
	let rc = 2.0 * (cbp7 / (cbp7 + pow7(25.0))).sqrt();
	let dl50 = lbp - 50.0;
	let sl = 1.0 + (0.015 * (dl50 * dl50)) / (20.0 + dl50 * dl50).sqrt();
	let sc = 1.0 + 0.045 * cbp;
	let sh = 1.0 + 0.015 * cbp * t;
	let rt = -(2.0 * dtheta).to_radians().sin() * rc;

	let dl = dlp / sl;
	let dc = dcp / sc;
	let dh = dhp_cap / sh;
	(dl * dl + dc * dc + dh * dh + rt * dc * dh).sqrt()
}

/// Composite a translucent colour over an opaque backdrop, source-over.
///
/// The blend is done in gamma-encoded sRGB, not linear light. That is not the
/// physically correct way light mixes, but it is what SVG and CSS specify, so
/// it is what the artwork's author saw when they chose the colour. Graphite
/// composites over white in gamma space for its own light/dark test, for the
/// same reason.
///
/// `alpha` is clamped to 0..=1. At 1.0 this returns `rgb` unchanged, so an
/// ordinary opaque design is not perturbed at all.
///
/// A non-finite alpha is treated as fully opaque. `f64::clamp` propagates NaN,
/// and `NaN as u8` saturates to 0 in Rust, so the obvious implementation turns
/// a garbage alpha into BLACK and sews it -- the one outcome worse than
/// ignoring the alpha. An alpha we cannot read is an unknown, and the
/// conservative reading of an unknown is the colour the author stated.
pub fn composite_over(rgb: [u8; 3], alpha: f64, backdrop: [u8; 3]) -> [u8; 3] {
	let a = if alpha.is_finite() { alpha.clamp(0.0, 1.0) } else { 1.0 };
	let mix = |c: u8, b: u8| -> u8 {
		let v = c as f64 * a + b as f64 * (1.0 - a);
		// Round rather than truncate: truncating biases every channel down,
		// which drifts a pale colour toward the next darker thread.
		v.round().clamp(0.0, 255.0) as u8
	};
	[mix(rgb[0], backdrop[0]), mix(rgb[1], backdrop[1]), mix(rgb[2], backdrop[2])]
}

/// The opaque colour a translucent paint reads as, or `None` if it cannot be
/// told apart from the backdrop.
///
/// Thread has no transparency: there is no such thing as 20% floss. So a
/// translucent shape has two honest renderings, and this picks between them:
///
///   - If what you would SEE is a distinct colour, sew that colour. 20% black
///     over white is a light grey, and light grey thread is the right answer.
///   - If what you would see is the backdrop, sew nothing. Below about two
///     just-noticeable differences the shape is invisible, and stitching it
///     would lay real thread, cost a colour slot and a thread change, and
///     show up as backdrop-coloured stitching on the garment.
///
/// `min_de` is in CIEDE2000 units, where 1.0 is roughly one JND. Pass 0.0 to
/// disable the skip and always return a colour.
pub fn opaque_equivalent(rgb: [u8; 3], alpha: f64, backdrop: [u8; 3], min_de: f64) -> Option<[u8; 3]> {
	let out = composite_over(rgb, alpha, backdrop);

	// An OPAQUE shape is always stitched, however close to the backdrop it
	// lands. This is not a detail. The skip exists because translucency is
	// something thread cannot reproduce -- it is not licence to second-guess
	// an explicit colour. White artwork on a white artboard is an ordinary
	// design, and the Jurassic Park example in this repository is exactly
	// that; dropping it would silently delete real stitching from a file that
	// sews correctly today.
	let translucent = alpha.is_finite() && alpha < 1.0;
	if !translucent || min_de <= 0.0 {
		return Some(out);
	}

	// Compare the composited colour with the backdrop, not the alpha with a
	// threshold: whether a shape is visible depends on its colour as well as
	// its opacity. 10% black over white is plainly visible; 10% white is not.
	if ciede2000(srgb_to_lab(out), srgb_to_lab(backdrop)) < min_de {
		return None;
	}
	Some(out)
}

#[cfg(test)]
mod tests {
	use super::*;

	/// The 34 pairs from Sharma, Wu and Dalal (2005), each `[L1, a1, b1, L2,
	/// a2, b2, dE00]`. They exist to exercise the branches ordinary colours
	/// never reach, which is why an implementation that reads correctly can
	/// still fail here.
	const SHARMA: [[f64; 7]; 34] = [
		[50.0000, 2.6772, -79.7751, 50.0000, 0.0000, -82.7485, 2.0425],
		[50.0000, 3.1571, -77.2803, 50.0000, 0.0000, -82.7485, 2.8615],
		[50.0000, 2.8361, -74.0200, 50.0000, 0.0000, -82.7485, 3.4412],
		[50.0000, -1.3802, -84.2814, 50.0000, 0.0000, -82.7485, 1.0000],
		[50.0000, -1.1848, -84.8006, 50.0000, 0.0000, -82.7485, 1.0000],
		[50.0000, -0.9009, -85.5211, 50.0000, 0.0000, -82.7485, 1.0000],
		[50.0000, 0.0000, 0.0000, 50.0000, -1.0000, 2.0000, 2.3669],
		[50.0000, -1.0000, 2.0000, 50.0000, 0.0000, 0.0000, 2.3669],
		[50.0000, 2.4900, -0.0010, 50.0000, -2.4900, 0.0009, 7.1792],
		[50.0000, 2.4900, -0.0010, 50.0000, -2.4900, 0.0010, 7.1792],
		[50.0000, 2.4900, -0.0010, 50.0000, -2.4900, 0.0011, 7.2195],
		[50.0000, 2.4900, -0.0010, 50.0000, -2.4900, 0.0012, 7.2195],
		[50.0000, -0.0010, 2.4900, 50.0000, 0.0009, -2.4900, 4.8045],
		[50.0000, -0.0010, 2.4900, 50.0000, 0.0010, -2.4900, 4.8045],
		[50.0000, -0.0010, 2.4900, 50.0000, 0.0011, -2.4900, 4.7461],
		[50.0000, 2.5000, 0.0000, 50.0000, 0.0000, -2.5000, 4.3065],
		[50.0000, 2.5000, 0.0000, 73.0000, 25.0000, -18.0000, 27.1492],
		[50.0000, 2.5000, 0.0000, 61.0000, -5.0000, 29.0000, 22.8977],
		[50.0000, 2.5000, 0.0000, 56.0000, -27.0000, -3.0000, 31.9030],
		[50.0000, 2.5000, 0.0000, 58.0000, 24.0000, 15.0000, 19.4535],
		[50.0000, 2.5000, 0.0000, 50.0000, 3.1736, 0.5854, 1.0000],
		[50.0000, 2.5000, 0.0000, 50.0000, 3.2972, 0.0000, 1.0000],
		[50.0000, 2.5000, 0.0000, 50.0000, 1.8634, 0.5757, 1.0000],
		[50.0000, 2.5000, 0.0000, 50.0000, 3.2592, 0.3350, 1.0000],
		[60.2574, -34.0099, 36.2677, 60.4626, -34.1751, 39.4387, 1.2644],
		[63.0109, -31.0961, -5.8663, 62.8187, -29.7946, -4.0864, 1.2630],
		[61.2901, 3.7196, -5.3901, 61.4292, 2.2480, -4.9620, 1.8731],
		[35.0831, -44.1164, 3.7933, 35.0232, -40.0716, 1.5901, 1.8645],
		[22.7233, 20.0904, -46.6940, 23.0331, 14.9730, -42.5619, 2.0373],
		[36.4612, 47.8580, 18.3852, 36.2715, 50.5065, 21.2231, 1.4146],
		[90.8027, -2.0831, 1.4410, 91.1528, -1.6435, 0.0447, 1.4441],
		[90.9257, -0.5406, -0.9208, 88.6381, -0.8985, -0.7239, 1.5381],
		[6.7747, -0.2908, -2.4247, 5.8714, -0.0985, -2.2286, 0.6377],
		[2.0776, 0.0795, -1.1350, 0.9033, -0.0636, -0.5514, 0.9082],
	];

	#[test]
	fn ciede2000_matches_the_published_test_data() {
		let mut worst: f64 = 0.0;
		for row in SHARMA {
			let got = ciede2000([row[0], row[1], row[2]], [row[3], row[4], row[5]]);
			worst = worst.max((got - row[6]).abs());
		}
		// The published values are rounded to four decimals, so this is exact
		// agreement rather than a tolerance wide enough to hide a defect.
		assert!(worst < 1e-4, "worst disagreement with the published data: {worst}");
	}

	/// A test never seen to fail has not been verified. Plain Euclidean
	/// distance in Lab is the thing CIEDE2000 replaces, and the published data
	/// must reject it.
	#[test]
	fn the_published_data_rejects_plain_euclidean_lab() {
		let mut worst: f64 = 0.0;
		for row in SHARMA {
			let dl = row[3] - row[0];
			let da = row[4] - row[1];
			let db = row[5] - row[2];
			let e = (dl * dl + da * da + db * db).sqrt();
			worst = worst.max((e - row[6]).abs());
		}
		assert!(worst > 1.0, "the test data cannot tell the formulae apart: {worst}");
	}

	#[test]
	fn ciede2000_is_symmetric_and_zero_on_itself() {
		for row in SHARMA {
			let (p, q) = ([row[0], row[1], row[2]], [row[3], row[4], row[5]]);
			assert!((ciede2000(p, q) - ciede2000(q, p)).abs() < 1e-12);
			assert!(ciede2000(p, p) < 1e-12);
		}
	}

	#[test]
	fn srgb_lands_on_the_known_lab_anchors() {
		let w = srgb_to_lab([255, 255, 255]);
		assert!((w[0] - 100.0).abs() < 0.01, "white L* {}", w[0]);
		assert!(w[1].abs() < 0.01 && w[2].abs() < 0.02, "white is not neutral: {w:?}");

		let k = srgb_to_lab([0, 0, 0]);
		assert!(k[0].abs() < 1e-9, "black L* {}", k[0]);

		// Mid grey sits near L* 53.6, not 50: sRGB is gamma encoded, and a
		// matcher that forgets that is wrong by a visible amount.
		let g = srgb_to_lab([128, 128, 128]);
		assert!((g[0] - 53.6).abs() < 0.2, "mid grey L* {}", g[0]);
	}

	#[test]
	fn opaque_paint_is_returned_untouched() {
		// The common case must be exactly identity, or this change would shift
		// the thread chosen for ordinary artwork.
		for rgb in [[0, 0, 0], [255, 255, 255], [246, 228, 78], [17, 99, 200]] {
			assert_eq!(composite_over(rgb, 1.0, [255, 255, 255]), rgb);
			assert_eq!(composite_over(rgb, 1.0, [0, 0, 0]), rgb);
			assert_eq!(opaque_equivalent(rgb, 1.0, [255, 255, 255], 2.0), Some(rgb));
		}
	}

	#[test]
	fn the_backdrop_decides_what_a_translucent_paint_becomes() {
		// 20% black is a light grey on white and a near-black on black. Thread
		// is opaque either way, so the backdrop is what makes the difference.
		assert_eq!(composite_over([0, 0, 0], 0.2, [255, 255, 255]), [204, 204, 204]);
		assert_eq!(composite_over([0, 0, 0], 0.2, [0, 0, 0]), [0, 0, 0]);
		assert_eq!(composite_over([255, 255, 255], 0.2, [0, 0, 0]), [51, 51, 51]);
	}

	#[test]
	fn a_shape_you_could_not_see_is_not_stitched() {
		let white = [255, 255, 255];
		// Invisible: 1% black on white.
		assert_eq!(opaque_equivalent([0, 0, 0], 0.01, white, 2.0), None);
		// Visible: 20% black on white is a grey anyone can see.
		assert_eq!(opaque_equivalent([0, 0, 0], 0.2, white, 2.0), Some([204, 204, 204]));
		// Fully transparent is never stitched.
		assert_eq!(opaque_equivalent([0, 0, 0], 0.0, white, 2.0), None);
		// White on white is invisible at any alpha BELOW one, which an alpha
		// threshold alone would get wrong.
		assert_eq!(opaque_equivalent(white, 0.5, white, 2.0), None);
		// But fully opaque white on white is a real design and must survive.
		assert_eq!(opaque_equivalent(white, 1.0, white, 2.0), Some(white));
		// And with the skip disabled, even the invisible case yields a colour.
		assert_eq!(opaque_equivalent([0, 0, 0], 0.01, white, 0.0), Some([252, 252, 252]));
	}

	#[test]
	fn compositing_is_monotonic_in_alpha() {
		// A guard against a sign or operand slip: more alpha must move the
		// result toward the paint, never away.
		let (paint, backdrop) = ([0u8, 0, 0], [255u8, 255, 255]);
		let mut last = 256i32;
		for step in 0..=20 {
			let got = composite_over(paint, step as f64 / 20.0, backdrop)[0] as i32;
			assert!(got <= last, "alpha {} gave {got}, after {last}", step as f64 / 20.0);
			last = got;
		}
		assert_eq!(last, 0, "full alpha must reach the paint exactly");
	}

	#[test]
	fn alpha_outside_the_range_is_clamped_not_wrapped() {
		let white = [255, 255, 255];
		assert_eq!(composite_over([0, 0, 0], 1.5, white), [0, 0, 0]);
		assert_eq!(composite_over([0, 0, 0], -0.5, white), white);
		// NaN is the dangerous one: clamp propagates it and `NaN as u8` is 0,
		// so the naive version sews BLACK. Opaque is the conservative reading.
		assert_eq!(composite_over([0, 0, 0], f64::NAN, white), [0, 0, 0], "NaN alpha means treat as opaque");
		assert_eq!(composite_over([17, 99, 200], f64::NAN, white), [17, 99, 200]);
		assert_eq!(composite_over([17, 99, 200], f64::INFINITY, white), [17, 99, 200]);
	}

	#[test]
	fn pow7_is_the_plain_power() {
		for x in [0.0_f64, 1.0, 2.5, 25.0, 137.25] {
			let want: f64 = x.powf(7.0);
			let got = pow7(x);
			assert!((got - want).abs() <= want.abs() * 1e-12, "pow7({x}) = {got}, want {want}");
		}
	}
}
