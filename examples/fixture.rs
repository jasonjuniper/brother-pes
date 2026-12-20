//! Encode an explicit stitch fixture to `.pes`.
//!
//! This exists to cross-check the Rust and Python implementations at the
//! FORMAT layer, where they must agree byte for byte. Feeding both the same
//! explicit point list isolates the encoder from the digitiser: the digitisers
//! do float geometry and may legitimately differ in the last unit, but the
//! encoder has no excuse.
//!
//!     cargo run --example fixture -- fixture.txt out.pes
//!
//! Fixture format, one token per line:
//!
//!     name MY DESIGN
//!     color 236 0 0      # starts a block, sRGB; matched to nearest thread
//!     0 0                # points, in 0.1 mm units
//!     100 0
//!     color 0 0 0        # next block
//!     50 50
//!
//! Blank lines and `#` comments are ignored.

use brother_pes::{ColorIndex, Pattern};
use std::io::Write;

fn main() {
	let args: Vec<String> = std::env::args().collect();
	if args.len() < 3 {
		eprintln!("usage: fixture <fixture.txt> <out.pes>");
		std::process::exit(2);
	}
	let text = match std::fs::read_to_string(&args[1]) {
		Ok(t) => t,
		Err(e) => {
			eprintln!("cannot read {}: {e}", args[1]);
			std::process::exit(1);
		}
	};

	let mut pattern = Pattern::new("FIXTURE");
	let mut pts: Vec<(i32, i32)> = Vec::new();
	let mut color = ColorIndex::default();
	let mut started = false;

	for (lineno, raw) in text.lines().enumerate() {
		let line = raw.split('#').next().unwrap_or("").trim();
		if line.is_empty() {
			continue;
		}
		let mut it = line.split_whitespace();
		let head = it.next().unwrap();
		match head {
			"name" => {
				// everything after the keyword, spaces included
				pattern.name = line["name".len()..].trim().to_string();
			}
			"color" => {
				if started && !pts.is_empty() {
					pattern.add(std::mem::take(&mut pts), color);
				}
				let v: Vec<u8> = it.filter_map(|t| t.parse().ok()).collect();
				if v.len() != 3 {
					eprintln!("line {}: color needs three 0-255 values", lineno + 1);
					std::process::exit(1);
				}
				color = ColorIndex::nearest([v[0], v[1], v[2]]);
				started = true;
			}
			_ => {
				let v: Vec<i32> = line.split_whitespace().filter_map(|t| t.parse().ok()).collect();
				if v.len() != 2 {
					eprintln!("line {}: expected 'x y', got {line:?}", lineno + 1);
					std::process::exit(1);
				}
				pts.push((v[0], v[1]));
			}
		}
	}
	if !pts.is_empty() {
		pattern.add(pts, color);
	}

	let bytes = match brother_pes::pes_bytes(&pattern) {
		Ok(b) => b,
		Err(e) => {
			eprintln!("cannot encode: {e}");
			std::process::exit(1);
		}
	};
	if let Err(e) = std::fs::write(&args[2], &bytes) {
		eprintln!("cannot write {}: {e}", args[2]);
		std::process::exit(1);
	}

	let st = brother_pes::design::stats(&pattern);
	let _ = writeln!(
		std::io::stderr(),
		"{} bytes, {} stitches, {} colour changes, {:.1} x {:.1} mm",
		bytes.len(),
		st.stitches,
		st.color_changes,
		st.width as f64 / 10.0,
		st.height as f64 / 10.0
	);
}
