//! Brother's built-in 64-slot thread table.
//!
//! Indices are 1-based as stored in the PEC colour table. The table is 61 real
//! threads from Brother's own Embroidery line plus 3 appliqué markers, which
//! occupy slots but are not thread: the machine stops at them for placement.
//!
//! # How the RGB values were established
//!
//! A `.pes` file stores an index, not a colour, so most files cannot confirm a
//! colour table at all. A v4+ file can: its addendum carries one true RGB
//! triple per colour used. `505642.pes` uses indices 1..=6, and **all six of
//! its triples match this table exactly** -- (14,31,124) Prussian Blue,
//! (10,85,163) Blue, (0,135,119) Teal Green, (75,107,175) Corn Flower Blue,
//! (237,23,31) Red, (209,92,0) Reddish Brown.
//!
//! That is six slots proven against a Brother-authored file. The rest come from
//! Brother's published Embroidery thread chart, which those six corroborate:
//! every one of the chart's 61 entries maps to exactly one slot here, and the
//! three left over are the appliqué markers. The thread codes are Brother's own
//! part numbers.
//!
//! An earlier version of this table carried community-sourced RGB values, 59 of
//! which were wrong -- right names and right order, wrong colours. The names and
//! ordering were never in doubt; only the colours were, and the file settled them.

/// A slot in the built-in table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thread {
	pub name: &'static str,
	/// Brother's part number, or empty for an appliqué marker.
	pub code: &'static str,
	pub rgb: [u8; 3],
}

impl Thread {
	/// Whether this slot is real thread, as opposed to an appliqué marker.
	pub const fn is_thread(&self) -> bool {
		!self.code.is_empty()
	}
}

const fn t(name: &'static str, code: &'static str, r: u8, g: u8, b: u8) -> Thread {
	Thread { name, code, rgb: [r, g, b] }
}

/// An appliqué marker: a slot the machine treats as a pause, not a colour.
/// Its RGB is only what software shows; nothing is sewn with it.
const fn marker(name: &'static str, r: u8, g: u8, b: u8) -> Thread {
	Thread { name, code: "", rgb: [r, g, b] }
}

/// The 64 slots, in palette order. `PALETTE[i]` is 1-based index `i + 1`.
pub static PALETTE: [Thread; 64] = [
	t("Prussian Blue", "007", 0x0E, 0x1F, 0x7C),
	t("Blue", "405", 0x0A, 0x55, 0xA3),
	t("Teal Green", "534", 0x00, 0x87, 0x77),
	t("Corn Flower Blue", "070", 0x4B, 0x6B, 0xAF),
	t("Red", "800", 0xED, 0x17, 0x1F),
	t("Reddish Brown", "337", 0xD1, 0x5C, 0x00),
	t("Magenta", "620", 0x91, 0x36, 0x97),
	t("Light Lilac", "810", 0xE4, 0x9A, 0xCB),
	t("Lilac", "612", 0x91, 0x5F, 0xAC),
	t("Mint Green", "502", 0x9E, 0xD6, 0x7D),
	t("Deep Gold", "214", 0xE8, 0xA9, 0x00),
	t("Orange", "208", 0xFE, 0xBA, 0x35),
	t("Yellow", "205", 0xFF, 0xFF, 0x00),
	t("Lime Green", "513", 0x70, 0xBC, 0x1F),
	t("Brass", "328", 0xBA, 0x98, 0x00),
	t("Silver", "005", 0xA8, 0xA8, 0xA8),
	t("Russet Brown", "330", 0x7D, 0x6F, 0x00),
	t("Cream Brown", "010", 0xFF, 0xFF, 0xB3),
	t("Pewter", "704", 0x4F, 0x55, 0x56),
	t("Black", "900", 0x00, 0x00, 0x00),
	t("Ultramarine", "406", 0x0B, 0x3D, 0x91),
	t("Royal Purple", "869", 0x77, 0x01, 0x76),
	t("Dark Gray", "707", 0x29, 0x31, 0x33),
	t("Dark Brown", "058", 0x2A, 0x13, 0x01),
	t("Deep Rose", "086", 0xF6, 0x4A, 0x8A),
	t("Light Brown", "323", 0xB2, 0x76, 0x24),
	t("Salmon Pink", "079", 0xFC, 0xBB, 0xC4),
	t("Vermilion", "030", 0xFE, 0x37, 0x0F),
	t("White", "001", 0xF0, 0xF0, 0xF0),
	t("Violet", "613", 0x6A, 0x1C, 0x8A),
	t("Seacrest", "542", 0xA8, 0xDD, 0xC4),
	t("Sky Blue", "019", 0x25, 0x84, 0xBB),
	t("Pumpkin", "126", 0xFE, 0xB3, 0x43),
	t("Cream Yellow", "812", 0xFF, 0xF0, 0x8D),
	t("Khaki", "348", 0xD0, 0xA6, 0x60),
	t("Clay Brown", "339", 0xD1, 0x54, 0x00),
	t("Leaf Green", "509", 0x66, 0xBA, 0x49),
	t("Peacock Blue", "415", 0x13, 0x4A, 0x76),
	t("Gray", "817", 0x87, 0x87, 0x87),
	t("Warm Gray", "399", 0xD8, 0xCC, 0xC6),
	t("Dark Olive", "517", 0x43, 0x56, 0x07),
	t("Linen", "307", 0xFE, 0xE3, 0xC5),
	t("Pink", "085", 0xF9, 0x93, 0xBC),
	t("Deep Green", "808", 0x00, 0x38, 0x22),
	t("Lavender", "804", 0xB2, 0xAF, 0xD4),
	t("Wisteria Violet", "607", 0x68, 0x6A, 0xB0),
	t("Beige", "843", 0xEF, 0xE3, 0xB9),
	t("Carmine", "807", 0xF7, 0x38, 0x66),
	t("Amber Red", "333", 0xB5, 0x4C, 0x64),
	t("Olive Green", "519", 0x13, 0x2B, 0x1A),
	t("Dark Fuchsia", "107", 0xC7, 0x01, 0x56),
	t("Tangerine", "209", 0xFE, 0x9E, 0x32),
	t("Light Blue", "017", 0xA8, 0xDE, 0xEB),
	t("Emerald Green", "507", 0x00, 0x67, 0x3E),
	t("Purple", "614", 0x4E, 0x29, 0x90),
	t("Moss Green", "515", 0x2F, 0x7E, 0x20),
	t("Flesh Pink", "124", 0xFD, 0xD9, 0xDE),
	t("Harvest Gold", "206", 0xFF, 0xD9, 0x11),
	t("Electric Blue", "420", 0x09, 0x5B, 0xA6),
	t("Lemon Yellow", "202", 0xF0, 0xF9, 0x70),
	t("Fresh Green", "027", 0xE3, 0xF3, 0x5B),
	marker("Applique Material", 0xFF, 0xC8, 0x64),
	marker("Applique Position", 0xFF, 0xC8, 0xC8),
	marker("Applique", 0xFF, 0xC8, 0xC8),
];

/// A 1-based index into [`PALETTE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ColorIndex(u8);

impl ColorIndex {
	/// Clamped into 1..=64, since the format has no other slots.
	pub fn new(index: u8) -> Self {
		ColorIndex(index.clamp(1, 64))
	}

	pub fn get(self) -> u8 {
		self.0
	}

	pub fn thread(self) -> &'static Thread {
		&PALETTE[(self.0 - 1) as usize]
	}

	pub fn rgb(self) -> [u8; 3] {
		self.thread().rgb
	}

	pub fn name(self) -> &'static str {
		self.thread().name
	}

	/// Brother's part number for this slot, empty for an appliqué marker.
	pub fn code(self) -> &'static str {
		self.thread().code
	}

	/// Nearest real thread to an arbitrary colour, by CIEDE2000 in CIELAB.
	///
	/// This was weighted Euclidean distance in gamma-encoded sRGB, which is
	/// cheap and wrong in a specific way: sRGB is not perceptually uniform, so
	/// one distance means different things in different parts of it. The
	/// failure is not random -- it is worst among close mid-tones, which is
	/// where this 64-entry table is densest and where a wrong answer is most
	/// likely to be noticed on the garment.
	///
	/// Appliqué markers are skipped. They are not thread, and one of them is
	/// (255, 200, 200) -- a plausible pale pink, so a matcher that considered
	/// them would answer "stop for appliqué" to an ordinary fill colour.
	pub fn nearest(rgb: [u8; 3]) -> Self {
		let want = crate::color::srgb_to_lab(rgb);
		let mut best = 1u8;
		let mut best_d = f64::INFINITY;
		for (i, th) in PALETTE.iter().enumerate() {
			if !th.is_thread() {
				continue;
			}
			let d = crate::color::ciede2000(want, crate::color::srgb_to_lab(th.rgb));
			// Switch only on a difference large enough to see. A CIEDE2000 of
			// 1.0 is about one just-noticeable difference, so 1e-9 is far
			// below anything perceptual and far above float noise. Without it
			// a last-bit disagreement between this and the Python mirror could
			// flip a near-tie and change the file; with it, the earlier entry
			// wins and both implementations agree.
			if d < best_d - 1e-9 {
				best_d = d;
				best = (i + 1) as u8;
			}
		}
		ColorIndex(best)
	}
}

impl Default for ColorIndex {
	fn default() -> Self {
		// Black
		ColorIndex(20)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn palette_has_64_slots_of_which_61_are_thread() {
		assert_eq!(PALETTE.len(), 64);
		assert_eq!(PALETTE.iter().filter(|th| th.is_thread()).count(), 61);
		assert_eq!(PALETTE.iter().filter(|th| !th.is_thread()).count(), 3);
	}

	/// The measurement this table rests on: `505642.pes` writes these six RGB
	/// triples in its v4+ addendum for indices 1..=6. If an edit moves any of
	/// them, the table no longer agrees with a Brother-authored file.
	#[test]
	fn the_six_values_verified_against_a_brother_file() {
		let truth: [(u8, [u8; 3], &str); 6] = [
			(1, [14, 31, 124], "007"),
			(2, [10, 85, 163], "405"),
			(3, [0, 135, 119], "534"),
			(4, [75, 107, 175], "070"),
			(5, [237, 23, 31], "800"),
			(6, [209, 92, 0], "337"),
		];
		for (index, rgb, code) in truth {
			let slot = ColorIndex::new(index);
			assert_eq!(slot.rgb(), rgb, "slot {index} ({}) RGB", slot.name());
			assert_eq!(slot.code(), code, "slot {index} ({}) code", slot.name());
			// And the colour must round-trip back to its own slot.
			assert_eq!(ColorIndex::nearest(rgb).get(), index, "{} should match itself", slot.name());
		}
	}

	#[test]
	fn every_thread_matches_itself() {
		for (i, th) in PALETTE.iter().enumerate() {
			if !th.is_thread() {
				continue;
			}
			assert_eq!(ColorIndex::nearest(th.rgb).get(), (i + 1) as u8, "{} should match itself", th.name);
		}
	}

	/// An appliqué marker is a pause, not a colour. Returning one for a fill
	/// would make the machine stop for placement mid-design.
	#[test]
	fn applique_markers_are_never_matched() {
		for th in PALETTE.iter().filter(|th| !th.is_thread()) {
			let got = ColorIndex::nearest(th.rgb);
			assert!(got.thread().is_thread(), "{:?} returned the marker {}", th.rgb, got.name());
		}
		// The pale pink that made this reachable at all.
		assert!(ColorIndex::nearest([0xFF, 0xC8, 0xC8]).thread().is_thread());
		assert!(ColorIndex::nearest([0xFF, 0xC8, 0x64]).thread().is_thread());
	}

	#[test]
	fn every_thread_carries_a_brother_code() {
		for th in PALETTE.iter().filter(|th| th.is_thread()) {
			assert!(!th.code.is_empty(), "{} has no code", th.name);
			assert!(th.code.len() == 3 && th.code.bytes().all(|b| b.is_ascii_digit()), "{} has an odd code {:?}", th.name, th.code);
		}
	}

	#[test]
	fn known_mappings() {
		assert_eq!(ColorIndex::nearest([0, 0, 0]).get(), 20); // Black
		assert_eq!(ColorIndex::nearest([255, 255, 255]).name(), "White");
		assert_eq!(ColorIndex::nearest([237, 23, 31]).name(), "Red");
	}

	#[test]
	fn index_is_clamped() {
		assert_eq!(ColorIndex::new(0).get(), 1);
		assert_eq!(ColorIndex::new(200).get(), 64);
	}
}
