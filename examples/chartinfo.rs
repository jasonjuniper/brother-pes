//! Load a GIMP palette and report what the matcher sees in it.
//!
//!     cargo run --example chartinfo -- "InkStitch Isacord Polyester.gpl" [#rrggbb ...]
//!
//! With colours given, it prints the thread each would be matched to and the
//! machine slot that thread would be stored as -- which is the whole point of a
//! chart: the spool is real, the slot is what the file can carry.

use brother_pes::chart::{thread_list, thread_list_text, ThreadChart};

fn main() {
	let mut args = std::env::args().skip(1);
	let Some(path) = args.next() else {
		eprintln!("usage: chartinfo <chart.gpl> [#rrggbb ...]");
		std::process::exit(2);
	};
	let text = match std::fs::read_to_string(&path) {
		Ok(text) => text,
		Err(error) => {
			eprintln!("{path}: {error}");
			std::process::exit(1);
		}
	};
	let chart = match ThreadChart::from_gpl(&text) {
		Ok(chart) => chart,
		Err(error) => {
			eprintln!("{path}: {error}");
			std::process::exit(1);
		}
	};

	let coded = chart.threads.iter().filter(|th| !th.code.is_empty()).count();
	println!("{:<34} {:>4} threads, {:>4} with a part number", chart.name, chart.threads.len(), coded);

	let colours: Vec<[u8; 3]> = args
		.filter_map(|a| {
			let hex = a.trim_start_matches('#');
			u32::from_str_radix(hex, 16).ok().map(|v| [(v >> 16) as u8, (v >> 8) as u8, v as u8])
		})
		.collect();
	if !colours.is_empty() {
		println!();
		print!("{}", thread_list_text("CHARTINFO", &thread_list(&colours, Some(&chart)), Some(&chart)));
	}
}
