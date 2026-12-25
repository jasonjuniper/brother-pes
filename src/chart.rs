//! Real thread charts, and which spool to put on the machine.
//!
//! The `.pes` format stores an index into the machine's own built-in table, not
//! a colour, so the file can never carry "Isacord 1304". What a chart changes is
//! which *real* thread a design colour is matched to, and therefore what the
//! operator is told to load. The index written to the file is then the built-in
//! slot nearest that thread.
//!
//! That two-step matters. Matching straight to the built-in table picks whatever
//! of Brother's 61 colours is closest and says nothing about what to buy.
//! Matching to a chart first picks a thread that exists on a shelf, and only
//! then asks which slot the machine should display it in.
//!
//! Charts are read from GIMP palette (`.gpl`) files, the format Inkscape and
//! Ink/Stitch already use, so any chart in that form works -- a vendor's, or a
//! list of the spools you actually own.

use crate::palette::{ColorIndex, PALETTE};

/// One thread in a chart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartThread {
	/// The vendor's part number, as printed on the spool.
	pub code: String,
	pub name: String,
	pub rgb: [u8; 3],
}

/// A named set of real threads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadChart {
	pub name: String,
	pub threads: Vec<ChartThread>,
}

/// Why a chart could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChartError {
	/// The file did not begin with `GIMP Palette`.
	NotAPalette,
	/// The file parsed but held no usable colours.
	Empty,
}

impl core::fmt::Display for ChartError {
	fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
		match self {
			ChartError::NotAPalette => write!(f, "not a GIMP palette file (expected it to start with \"GIMP Palette\")"),
			ChartError::Empty => write!(f, "the palette file holds no colours"),
		}
	}
}

impl ThreadChart {
	/// The machine's own built-in table, as a chart.
	///
	/// Only the 61 real threads: the appliqué markers are not thread and cannot
	/// be loaded onto a machine.
	pub fn builtin() -> Self {
		ThreadChart {
			name: String::from("Brother Embroidery (built-in)"),
			threads: PALETTE
				.iter()
				.filter(|th| th.is_thread())
				.map(|th| ChartThread {
					code: String::from(th.code),
					name: String::from(th.name),
					rgb: th.rgb,
				})
				.collect(),
		}
	}

	/// Read a GIMP palette (`.gpl`).
	///
	/// Each colour line is `R G B` followed by a label. Ink/Stitch writes the
	/// thread number as the **last** whitespace-separated field of that label,
	/// so the name is everything before it -- "Deep Rose 086" is name "Deep
	/// Rose", code "086". A label with no trailing number keeps the whole label
	/// as the name and an empty code, which is what a hand-written palette of
	/// your own spools usually looks like.
	pub fn from_gpl(text: &str) -> Result<Self, ChartError> {
		let mut lines = text.lines();
		let first = lines.next().unwrap_or("").trim();
		if !first.starts_with("GIMP Palette") {
			return Err(ChartError::NotAPalette);
		}

		let mut name = String::new();
		let mut threads = Vec::new();
		for line in lines {
			let trimmed = line.trim();
			if trimmed.is_empty() || trimmed.starts_with('#') {
				continue;
			}
			if let Some(rest) = trimmed.strip_prefix("Name:") {
				// "Ink/Stitch: Isacord Polyester" -> "Isacord Polyester"
				let rest = rest.trim();
				name = String::from(rest.strip_prefix("Ink/Stitch:").unwrap_or(rest).trim());
				continue;
			}
			if trimmed.starts_with("Columns:") {
				continue;
			}

			let mut fields = trimmed.split_whitespace();
			let (Some(r), Some(g), Some(b)) = (fields.next(), fields.next(), fields.next()) else {
				continue;
			};
			let (Ok(r), Ok(g), Ok(b)) = (r.parse::<u16>(), g.parse::<u16>(), b.parse::<u16>()) else {
				continue;
			};
			if r > 255 || g > 255 || b > 255 {
				continue;
			}
			let label = fields.collect::<Vec<_>>().join(" ");
			let (thread_name, code) = split_label(&label);
			threads.push(ChartThread {
				code: String::from(code),
				name: String::from(thread_name),
				rgb: [r as u8, g as u8, b as u8],
			});
		}

		if threads.is_empty() {
			return Err(ChartError::Empty);
		}
		if name.is_empty() {
			name = String::from("Unnamed chart");
		}
		Ok(ThreadChart { name, threads })
	}

	/// Nearest thread in this chart to an arbitrary colour, by the same
	/// CIEDE2000 metric the built-in matcher uses.
	///
	/// A vendor chart is far denser than the 64-entry machine palette --
	/// Isacord alone has hundreds of shades -- so the gap between a perceptual
	/// metric and a distance in gamma sRGB matters more here, not less.
	pub fn nearest(&self, rgb: [u8; 3]) -> Option<&ChartThread> {
		let want = crate::color::srgb_to_lab(rgb);
		let mut best: Option<(&ChartThread, f64)> = None;
		for th in &self.threads {
			let d = crate::color::ciede2000(want, crate::color::srgb_to_lab(th.rgb));
			// See `ColorIndex::nearest`: only switch on a visible difference,
			// so the choice cannot turn on a last-bit disagreement.
			match best {
				Some((_, bd)) if d >= bd - 1e-9 => {}
				_ => best = Some((th, d)),
			}
		}
		best.map(|(th, _)| th)
	}
}

/// Split a `.gpl` label into name and trailing code.
fn split_label(label: &str) -> (&str, &str) {
	let label = label.trim();
	match label.rsplit_once(char::is_whitespace) {
		// A trailing field counts as a code only if it looks like a part number:
		// digits, possibly with letters or dashes, as vendors write them. A
		// label ending in an ordinary word ("Light Blue") keeps the whole label.
		Some((head, tail)) if looks_like_code(tail) => (head.trim(), tail),
		_ => (label, ""),
	}
}

fn looks_like_code(s: &str) -> bool {
	!s.is_empty() && s.chars().any(|c| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// One colour block's thread, in sewing order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadAssignment {
	/// 1-based position in the sewing order: the Nth thread change.
	pub position: usize,
	/// The index actually written to the file.
	pub index: ColorIndex,
	/// The real thread to load, if a chart was used.
	pub thread: Option<ChartThread>,
}

/// Choose the built-in slot for a real thread.
///
/// Matching a design colour to a chart and then the chart thread to a slot can
/// land somewhere different from matching the design colour to a slot directly,
/// because the chart thread is itself an approximation. That is the point: the
/// index should display the thread that is actually on the machine.
pub fn index_for(thread: &ChartThread) -> ColorIndex {
	ColorIndex::nearest(thread.rgb)
}

/// Build the operator's thread list for a sequence of block colours.
pub fn thread_list(block_colours: &[[u8; 3]], chart: Option<&ThreadChart>) -> Vec<ThreadAssignment> {
	block_colours
		.iter()
		.enumerate()
		.map(|(i, &rgb)| match chart.and_then(|c| c.nearest(rgb)) {
			Some(thread) => ThreadAssignment {
				position: i + 1,
				index: index_for(thread),
				thread: Some(thread.clone()),
			},
			None => ThreadAssignment {
				position: i + 1,
				index: ColorIndex::nearest(rgb),
				thread: None,
			},
		})
		.collect()
}

/// Render a thread list as plain text for the operator.
pub fn thread_list_text(design_name: &str, list: &[ThreadAssignment], chart: Option<&ThreadChart>) -> String {
	use core::fmt::Write as _;
	let mut out = String::new();
	let _ = writeln!(out, "Thread list for {design_name}");
	let _ = writeln!(out, "Chart: {}", chart.map(|c| c.name.as_str()).unwrap_or("built-in table only"));
	let _ = writeln!(out);
	let _ = writeln!(out, "  #  thread                           machine slot");
	for a in list {
		match &a.thread {
			Some(th) if !th.code.is_empty() => {
				let _ = writeln!(out, "{:>3}  {:<8} {:<23} {:>2} {}", a.position, th.code, th.name, a.index.get(), a.index.name());
			}
			Some(th) => {
				let _ = writeln!(out, "{:>3}  {:<32} {:>2} {}", a.position, th.name, a.index.get(), a.index.name());
			}
			None => {
				let _ = writeln!(out, "{:>3}  {:<32} {:>2} {}", a.position, "-", a.index.get(), a.index.name());
			}
		}
	}
	let _ = writeln!(out);
	let _ = writeln!(out, "The .pes file stores the machine slot, not the thread: the slot is what");
	let _ = writeln!(out, "the machine displays, and the thread column is what to actually load.");
	out
}

#[cfg(test)]
mod tests {
	use super::*;

	const SAMPLE: &str = "GIMP Palette\nName: Ink/Stitch: Test Chart\nColumns: 4\n# RGB Value\t\tColor Name Number\n  0\t  0\t  0\t                         Black    900\n240\t240\t240\t                         White    001\n237\t 23\t 31\t                           Red    800\n";

	#[test]
	fn reads_an_inkstitch_palette() {
		let chart = ThreadChart::from_gpl(SAMPLE).expect("should parse");
		assert_eq!(chart.name, "Test Chart", "the Ink/Stitch: prefix should be stripped");
		assert_eq!(chart.threads.len(), 3);
		assert_eq!(
			chart.threads[2],
			ChartThread {
				code: String::from("800"),
				name: String::from("Red"),
				rgb: [237, 23, 31]
			}
		);
	}

	#[test]
	fn rejects_what_is_not_a_palette() {
		assert_eq!(ThreadChart::from_gpl("#!/bin/sh\necho hi\n"), Err(ChartError::NotAPalette));
		assert_eq!(ThreadChart::from_gpl("GIMP Palette\nName: Empty\n"), Err(ChartError::Empty));
	}

	/// A label with no trailing part number is all name. Getting this wrong eats
	/// the last word of every colour in a hand-written chart.
	#[test]
	fn a_label_without_a_code_keeps_its_whole_name() {
		assert_eq!(split_label("Light Blue 017"), ("Light Blue", "017"));
		assert_eq!(split_label("Light Blue"), ("Light Blue", ""));
		assert_eq!(split_label("Red"), ("Red", ""));
		assert_eq!(split_label("Spool A-12"), ("Spool", "A-12"));
	}

	#[test]
	fn the_builtin_chart_is_61_threads_with_no_markers() {
		let chart = ThreadChart::builtin();
		assert_eq!(chart.threads.len(), 61);
		assert!(chart.threads.iter().all(|th| !th.code.is_empty()));
	}

	#[test]
	fn nearest_picks_the_obvious_thread() {
		let chart = ThreadChart::from_gpl(SAMPLE).unwrap();
		assert_eq!(chart.nearest([250, 10, 10]).unwrap().name, "Red");
		assert_eq!(chart.nearest([5, 5, 5]).unwrap().name, "Black");
	}

	#[test]
	fn a_thread_list_names_the_spool_and_the_slot() {
		let chart = ThreadChart::from_gpl(SAMPLE).unwrap();
		let list = thread_list(&[[250, 10, 10], [0, 0, 0]], Some(&chart));
		assert_eq!(list.len(), 2);
		assert_eq!(list[0].position, 1);
		assert_eq!(list[0].thread.as_ref().unwrap().code, "800");
		// Red 800 is (237,23,31), which is slot 5 exactly.
		assert_eq!(list[0].index.get(), 5);
		assert_eq!(list[1].index.get(), 20, "black is slot 20");

		let text = thread_list_text("DEMO", &list, Some(&chart));
		assert!(text.contains("Test Chart"), "the chart should be named");
		assert!(text.contains("800"), "the part number is the point");
	}

	#[test]
	fn without_a_chart_the_list_still_gives_slots() {
		let list = thread_list(&[[237, 23, 31]], None);
		assert_eq!(list[0].index.get(), 5);
		assert!(list[0].thread.is_none());
		assert!(thread_list_text("DEMO", &list, None).contains("built-in table only"));
	}
}

// ---------------------------------------------------------------- bundled

/// A chart compiled into the crate.
///
/// Graphite builds to WebAssembly, where there is no filesystem to read a
/// `.gpl` from, so the charts a user can pick in the editor have to be here.
/// [`ThreadChart::from_gpl`] still handles a file where one is available.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BundledChart {
	/// Match against the machine's own 61 threads. No vendor lookup.
	#[default]
	Builtin,
	/// Isacord 40wt polyester, the common commercial thread.
	Isacord,
	MadeiraPolyneon,
	MadeiraRayon,
	/// Brother's own Embroidery line: the chart the built-in table is drawn from.
	BrotherEmbroidery,
	BrotherCountry,
}

impl BundledChart {
	/// Every chart, in the order a chooser should show them.
	pub const ALL: [BundledChart; 6] = [
		BundledChart::Builtin,
		BundledChart::Isacord,
		BundledChart::MadeiraPolyneon,
		BundledChart::MadeiraRayon,
		BundledChart::BrotherEmbroidery,
		BundledChart::BrotherCountry,
	];

	/// A short label for a menu.
	pub const fn label(self) -> &'static str {
		match self {
			BundledChart::Builtin => "Machine palette",
			BundledChart::Isacord => "Isacord Polyester",
			BundledChart::MadeiraPolyneon => "Madeira Polyneon",
			BundledChart::MadeiraRayon => "Madeira Rayon",
			BundledChart::BrotherEmbroidery => "Brother Embroidery",
			BundledChart::BrotherCountry => "Brother Country",
		}
	}

	/// The chart itself.
	///
	/// Parsing is done on demand rather than kept in a static, because a chart
	/// is read once per export and the largest is under 400 threads.
	pub fn load(self) -> ThreadChart {
		let text = match self {
			BundledChart::Builtin => return ThreadChart::builtin(),
			BundledChart::Isacord => include_str!("../charts/isacord-polyester.gpl"),
			BundledChart::MadeiraPolyneon => include_str!("../charts/madeira-polyneon.gpl"),
			BundledChart::MadeiraRayon => include_str!("../charts/madeira-rayon.gpl"),
			BundledChart::BrotherEmbroidery => include_str!("../charts/brother-embroidery.gpl"),
			BundledChart::BrotherCountry => include_str!("../charts/brother-country.gpl"),
		};
		// The files ship with the crate and are covered by a test, so a parse
		// failure here is a packaging fault, not a user error; falling back to
		// the built-in table keeps an export working rather than failing it.
		ThreadChart::from_gpl(text).unwrap_or_else(|_| ThreadChart::builtin())
	}
}

#[cfg(test)]
mod bundled_tests {
	use super::*;

	/// Every bundled chart must parse, and must do so into something with real
	/// part numbers -- otherwise `load()` silently falls back and a user who
	/// picked Isacord quietly gets the machine palette instead.
	#[test]
	fn every_bundled_chart_parses() {
		let expected: [(BundledChart, usize); 6] = [
			(BundledChart::Builtin, 61),
			(BundledChart::Isacord, 398),
			(BundledChart::MadeiraPolyneon, 349),
			(BundledChart::MadeiraRayon, 357),
			(BundledChart::BrotherEmbroidery, 61),
			(BundledChart::BrotherCountry, 61),
		];
		for (which, count) in expected {
			let chart = which.load();
			assert_eq!(chart.threads.len(), count, "{} thread count", which.label());
			assert!(chart.threads.iter().all(|th| !th.code.is_empty()), "{} should have a part number on every thread", which.label());
			assert!(!chart.name.is_empty());
		}
	}

	/// The six values a Brother-authored file confirms must survive the trip
	/// through the bundled Brother chart.
	#[test]
	fn the_brother_chart_still_agrees_with_the_file() {
		let chart = BundledChart::BrotherEmbroidery.load();
		for (rgb, code) in [
			([14u8, 31, 124], "007"),
			([10, 85, 163], "405"),
			([0, 135, 119], "534"),
			([75, 107, 175], "070"),
			([237, 23, 31], "800"),
			([209, 92, 0], "337"),
		] {
			let hit = chart.nearest(rgb).expect("chart is not empty");
			assert_eq!(hit.rgb, rgb, "exact colour should match exactly");
			assert_eq!(hit.code, code, "part number for {rgb:?}");
		}
	}

	#[test]
	fn a_real_chart_beats_the_machine_palette_for_choice() {
		// The point of a vendor chart: far more colours to pick from.
		assert!(BundledChart::Isacord.load().threads.len() > BundledChart::Builtin.load().threads.len() * 6);
	}
}
