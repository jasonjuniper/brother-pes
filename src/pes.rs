//! Brother PES / PEC encoding and decoding.
//!
//! Every constant here was verified byte-for-byte against Brother-authored
//! files (`JP 43134.pes`, a `#PES0001` file with 14 colours, and `505642.pes`,
//! a `#PES0050` file with 6). Where the two public reverse-engineering sources
//! disagree, the files decided it, and the comment says so.
//!
//! # Findings that differ from both published sources
//!
//! * The stitch list starts at `PEC+0x210`, **not** `PEC+0x214`. libpes
//!   documents 0x214 and calls the preceding 4 bytes unknown; the edutech wiki
//!   reads them as `0x9000 - minX/minY`. Both are wrong: they are an ordinary
//!   long-form **jump** record positioning the needle at the first stitch.
//!   Decoding from 0x210 puts the walked bounding box at exactly `(0, 0)` with
//!   exactly the width and height in the second header, in both files.
//! * A colour change is **three** bytes: `0xFE 0xB0 <seq>`, `<seq>` alternating
//!   2, 1, 2, 1... libpes documents two. Consuming two desynchronises every
//!   stitch after the first colour change.
//! * The `0xFF` terminator is the last stitch byte, immediately before the
//!   thumbnail section the u16 at 0x202 points to, i.e. at `thumb_start - 1`.
//! * Command nibbles follow edutech: `0x9_` jump, `0xA_` trim. libpes's
//!   "trim = bit 6 (0x40)" never occurs in either file.
//!
//! Coordinates are in units of 0.1 mm throughout.

use crate::palette::ColorIndex;

// ------------------------------------------------------------------ constants

pub const PES_V1_SIG: &[u8; 8] = b"#PES0001";

/// "LA:" plus a 16-character name.
pub const PEC_LABEL_FIELD: usize = 19;
/// The PEC first part is exactly 512 bytes.
pub const PEC_FIRST_PART: usize = 0x200;
/// Measured: the stitch list begins here, not at 0x214.
pub const PEC_STITCH_START: usize = 0x210;

pub const THUMB_W_BYTES: usize = 6; // 48 px
pub const THUMB_H: usize = 38;
pub const THUMB_SIZE: usize = THUMB_W_BYTES * THUMB_H; // 228

/// Long-form command nibble `0x9_` once the 0x80 long bit is set.
pub const CMD_JUMP: u8 = 0x10;
/// Long-form command nibble `0xA_`.
pub const CMD_TRIM: u8 = 0x20;

pub const STOP: u8 = 0xFE;
pub const END: u8 = 0xFF;

/// Short form covers -64..=63.
pub const MAX_SHORT: i32 = 63;
pub const MIN_SHORT: i32 = -64;
/// 12.7 mm, the machine's longest single stitch.
pub const MAX_STITCH: i32 = 127;
/// Moves longer than 7 mm inside a block become jumps rather than stitches.
pub const JUMP_THRESHOLD: i32 = 70;

/// The widest delta a 12-bit long-form record can carry.
const MAX_LONG: i32 = 2047;

// ------------------------------------------------------------------ model

/// A point in 0.1 mm units.
pub type Point = (i32, i32);

/// A run of stitches in one thread colour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
	pub points: Vec<Point>,
	pub color: ColorIndex,
}

impl Block {
	pub fn new(points: impl IntoIterator<Item = Point>, color: ColorIndex) -> Self {
		Block {
			points: points.into_iter().collect(),
			color,
		}
	}

	pub fn is_empty(&self) -> bool {
		self.points.is_empty()
	}
}

/// An ordered set of colour blocks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pattern {
	pub blocks: Vec<Block>,
	pub name: String,
}

/// A bounding box in 0.1 mm units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
	pub min_x: i32,
	pub min_y: i32,
	pub max_x: i32,
	pub max_y: i32,
}

impl Bounds {
	pub fn width(&self) -> i32 {
		self.max_x - self.min_x
	}
	pub fn height(&self) -> i32 {
		self.max_y - self.min_y
	}
}

/// Anything that can go wrong writing a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PesError {
	/// The pattern contained no stitches at all.
	Empty,
	/// PEC stores the colour count in one byte as `count - 1`.
	TooManyColors(usize),
	/// The design will not fit a 12-bit coordinate space.
	TooLarge { width: i32, height: i32 },
	/// PEC addresses its thumbnail section with a u16 relative to 0x200, so
	/// the encoded stitch list cannot be longer than that offset can reach.
	/// Hit by a design that is large AND densely filled, well past any hoop.
	StitchDataTooLong { bytes: usize },
	/// Only produced by the reader.
	Malformed(&'static str),
}

impl core::fmt::Display for PesError {
	fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
		match self {
			PesError::Empty => write!(f, "pattern has no stitches"),
			PesError::StitchDataTooLong { bytes } => write!(f, "stitch data is {bytes} bytes; PEC can address at most {}", u16::MAX),
			PesError::TooManyColors(n) => {
				write!(f, "{n} colour blocks; PEC stores at most 255")
			}
			PesError::TooLarge { width, height } => write!(f, "design is {:.1} x {:.1} mm, too large for the PEC coordinate space", *width as f64 / 10.0, *height as f64 / 10.0),
			PesError::Malformed(m) => write!(f, "malformed PES file: {m}"),
		}
	}
}

impl std::error::Error for PesError {}

impl Pattern {
	pub fn new(name: impl Into<String>) -> Self {
		Pattern {
			blocks: Vec::new(),
			name: name.into(),
		}
	}

	/// Append a colour block. Empty blocks are ignored.
	pub fn add(&mut self, points: impl IntoIterator<Item = Point>, color: ColorIndex) -> &mut Self {
		let b = Block::new(points, color);
		if !b.is_empty() {
			self.blocks.push(b);
		}
		self
	}

	/// Blocks that actually carry stitches.
	pub fn live_blocks(&self) -> impl Iterator<Item = &Block> {
		self.blocks.iter().filter(|b| !b.is_empty())
	}

	pub fn stitch_count(&self) -> usize {
		self.blocks.iter().map(|b| b.points.len()).sum()
	}

	/// `None` when the pattern holds no points.
	pub fn bounds(&self) -> Option<Bounds> {
		let mut it = self.blocks.iter().flat_map(|b| b.points.iter().copied());
		let (x0, y0) = it.next()?;
		let mut b = Bounds {
			min_x: x0,
			min_y: y0,
			max_x: x0,
			max_y: y0,
		};
		for (x, y) in it {
			b.min_x = b.min_x.min(x);
			b.max_x = b.max_x.max(x);
			b.min_y = b.min_y.min(y);
			b.max_y = b.max_y.max(y);
		}
		Some(b)
	}

	/// The colour table as it will be written, one entry per live block.
	pub fn color_table(&self) -> Vec<u8> {
		self.live_blocks().map(|b| b.color.get()).collect()
	}

	/// Merge neighbouring blocks that use the same thread.
	///
	/// Each boundary costs a colour change and a trim on the machine. Only
	/// *adjacent* blocks are merged: reordering non-adjacent ones would change
	/// which shape sits on top, and that is a visual decision, not a mechanical
	/// one.
	pub fn merge_adjacent(&mut self) {
		let mut out: Vec<Block> = Vec::with_capacity(self.blocks.len());
		for b in self.blocks.drain(..) {
			if b.is_empty() {
				continue;
			}
			match out.last_mut() {
				Some(prev) if prev.color == b.color => prev.points.extend(b.points),
				_ => out.push(b),
			}
		}
		self.blocks = out;
	}
}

// ------------------------------------------------------------------ rounding

/// Round half to even, matching Python's `round()`.
///
/// This exists so the Rust and Python implementations emit byte-identical
/// files. Rust's `f64::round` rounds half away from zero, so on an exact .5 the
/// two disagree, a stitch lands one unit out, and every later delta shifts --
/// a difference that is invisible in a preview and obvious in a byte diff.
/// (`f64::round_ties_even` would do, but it is only stable from Rust 1.77 and
/// this crate targets 1.70.)
fn round_half_even(v: f64) -> i32 {
	let floor = v.floor();
	let diff = v - floor;
	// Round up when past the midpoint, or exactly on it with an odd floor
	// (so the result lands on the even neighbour).
	let up = diff > 0.5 || (diff == 0.5 && (floor as i64) % 2 != 0);
	(if up { floor + 1.0 } else { floor }) as i32
}

// ------------------------------------------------------------------ encoding

/// Append one coordinate.
///
/// Short form when the value fits -64..=63 and carries no command flags;
/// otherwise the 12-bit long form with the 0x80 bit set.
///
/// The short-form range is the conservative one. The edutech wiki says values
/// "below 127" may be written short, but 64..=127 written short decodes as
/// negative under the 7-bit two's-complement rule that both libpes and the real
/// files use.
fn encode_coord(out: &mut Vec<u8>, value: i32, flags: u8) {
	if flags == 0 && (MIN_SHORT..=MAX_SHORT).contains(&value) {
		out.push((value as u8) & 0x7F);
		return;
	}
	let v = (value as u32) & 0x0FFF;
	out.push(0x80 | flags | ((v >> 8) as u8 & 0x0F));
	out.push((v & 0xFF) as u8);
}

/// One stitch record.
///
/// If either coordinate needs the long form, both get it: a mixed pair is legal
/// but needlessly fragile.
fn encode_stitch(out: &mut Vec<u8>, dx: i32, dy: i32, flags: u8) {
	let long_needed = flags != 0 || !(MIN_SHORT..=MAX_SHORT).contains(&dx) || !(MIN_SHORT..=MAX_SHORT).contains(&dy);
	if long_needed {
		encode_coord(out, dx, flags);
		encode_coord(out, dy, flags);
	} else {
		out.push((dx as u8) & 0x7F);
		out.push((dy as u8) & 0x7F);
	}
}

/// Split a move into steps none of which exceeds `limit` on either axis.
fn split_move(dx: i32, dy: i32, limit: i32) -> Vec<(i32, i32)> {
	let steps = {
		let sx = (dx.abs() + limit - 1) / limit;
		let sy = (dy.abs() + limit - 1) / limit;
		sx.max(sy).max(1)
	};
	let mut out = Vec::with_capacity(steps as usize);
	let (mut ax, mut ay) = (0i32, 0i32);
	for i in 1..=steps {
		let tx = round_half_even(dx as f64 * i as f64 / steps as f64);
		let ty = round_half_even(dy as f64 * i as f64 / steps as f64);
		out.push((tx - ax, ty - ay));
		ax = tx;
		ay = ty;
	}
	out
}

/// The encoded stitch stream plus the design size.
#[derive(Debug, Clone)]
pub struct EncodedStitches {
	pub bytes: Vec<u8>,
	pub width: i32,
	pub height: i32,
}

/// Encode a pattern's blocks into the PEC stitch byte stream.
///
/// Coordinates are normalised so the bounding box minimum is `(0, 0)`, which is
/// what real files do.
///
/// A move longer than `jump_threshold` inside a block becomes a JUMP rather
/// than a run of stitches. Without this, crossing from one disjoint filled
/// region to another sews a visible line straight across the design -- the most
/// common way a naive fill ruins a logo.
pub fn encode_stitches(pattern: &Pattern, jump_threshold: i32) -> Result<EncodedStitches, PesError> {
	let blocks: Vec<&Block> = pattern.live_blocks().collect();
	if blocks.is_empty() {
		return Err(PesError::Empty);
	}
	let b = pattern.bounds().ok_or(PesError::Empty)?;
	let (width, height) = (b.width(), b.height());

	let mut out: Vec<u8> = Vec::with_capacity(pattern.stitch_count() * 2 + 64);
	let (mut cx, mut cy) = (0i32, 0i32);
	let mut first = true;
	let mut seq: u8 = 2;

	for (bi, block) in blocks.iter().enumerate() {
		if bi > 0 {
			// colour change: 0xFE 0xB0 <seq>  -- three bytes, measured
			out.push(STOP);
			out.push(0xB0);
			out.push(seq);
			seq = if seq == 2 { 1 } else { 2 };
		}

		let (fx, fy) = block.points[0];
		let (tx, ty) = (fx - b.min_x, fy - b.min_y);
		let (jdx, jdy) = (tx - cx, ty - cy);
		if first || jdx != 0 || jdy != 0 {
			// The very first record in the file is this jump, and it lives at
			// PEC+0x210 -- what the published specs mislabel as unknown bytes.
			for (sdx, sdy) in split_move(jdx, jdy, MAX_LONG) {
				encode_stitch(&mut out, sdx, sdy, CMD_JUMP);
			}
			cx = tx;
			cy = ty;
			first = false;
		}

		for &(px, py) in &block.points[1..] {
			let (tx, ty) = (px - b.min_x, py - b.min_y);
			let (dx, dy) = (tx - cx, ty - cy);
			if dx == 0 && dy == 0 {
				continue;
			}
			if dx.abs().max(dy.abs()) > jump_threshold {
				// TRIM, not JUMP. Brother reserves JUMP for the move at the start
				// and the move after a colour change, where the thread is already
				// cut; a move between regions INSIDE one colour has to cut first,
				// or the machine drags the thread across the design. Measured on
				// 505642.pes (5 colour changes, 6 jumps, 15 trims) and JP 43134.pes
				// (13, 14, 10): in both, jumps == colour changes + 1 and no trim
				// ever follows a colour change.
				for (sdx, sdy) in split_move(dx, dy, MAX_LONG) {
					encode_stitch(&mut out, sdx, sdy, CMD_TRIM);
				}
			} else {
				for (sdx, sdy) in split_move(dx, dy, MAX_STITCH) {
					encode_stitch(&mut out, sdx, sdy, 0);
				}
			}
			cx = tx;
			cy = ty;
		}
	}

	out.push(END);
	Ok(EncodedStitches { bytes: out, width, height })
}

// ------------------------------------------------------------------ thumbnails

/// A 1-bit 48x38 preview: MSB first, top-left origin, stride 6 bytes.
pub fn render_thumbnail(points: &[Point], width: i32, height: i32) -> [u8; THUMB_SIZE] {
	let mut buf = [0u8; THUMB_SIZE];
	if points.is_empty() || width <= 0 || height <= 0 {
		return buf;
	}
	// a 1 px margin so the outline is not clipped
	let sx = (THUMB_W_BYTES as f64 * 8.0 - 2.0) / width as f64;
	let sy = (THUMB_H as f64 - 2.0) / height as f64;
	let s = sx.min(sy);
	for &(x, y) in points {
		let px = (x as f64 * s) as i32 + 1;
		let py = (y as f64 * s) as i32 + 1;
		if px >= 0 && px < (THUMB_W_BYTES * 8) as i32 && py >= 0 && py < THUMB_H as i32 {
			let idx = py as usize * THUMB_W_BYTES + (px as usize >> 3);
			buf[idx] |= 0x80u8 >> (px as usize & 7);
		}
	}
	buf
}

// ------------------------------------------------------------------ writer

/// Build the complete PEC block.
pub fn build_pec(pattern: &Pattern) -> Result<Vec<u8>, PesError> {
	let blocks: Vec<&Block> = pattern.live_blocks().collect();
	if blocks.is_empty() {
		return Err(PesError::Empty);
	}
	let colors: Vec<u8> = blocks.iter().map(|b| b.color.get()).collect();
	if colors.len() > 255 {
		return Err(PesError::TooManyColors(colors.len()));
	}

	let enc = encode_stitches(pattern, JUMP_THRESHOLD)?;
	if enc.width > 0xFFF || enc.height > 0xFFF {
		return Err(PesError::TooLarge { width: enc.width, height: enc.height });
	}

	let mut pec: Vec<u8> = Vec::with_capacity(PEC_FIRST_PART + 0x10 + enc.bytes.len() + 4096);

	// --- first part, exactly 512 bytes ---------------------------------
	pec.extend_from_slice(b"LA:");
	let mut label = [b' '; 16];
	for (i, ch) in pattern.name.chars().take(16).enumerate() {
		// Python encodes the label with errors="replace", producing b'?'.
		label[i] = if ch.is_ascii() && !ch.is_control() { ch as u8 } else { b'?' };
	}
	pec.extend_from_slice(&label);
	debug_assert_eq!(pec.len(), PEC_LABEL_FIELD);
	pec.push(0x0D); // CR at 0x13 -- measured
	pec.extend_from_slice(&[0x20; 11]); // 0x14..=0x1E
	pec.push(0x20); // 0x1F: 0x20 or 0xFF, both occur in real files
	pec.extend_from_slice(&0x00FFu16.to_le_bytes()); // 0x20
	pec.push(THUMB_W_BYTES as u8); // 0x22
	pec.push(THUMB_H as u8); // 0x23
	pec.extend_from_slice(&[0x20; 12]); // 0x24..=0x2F
	debug_assert_eq!(pec.len(), 0x30);
	pec.push((colors.len() - 1) as u8); // 0x30
	pec.extend_from_slice(&colors); // 0x31..
	pec.resize(PEC_FIRST_PART, 0x20);

	// --- second header, then stitches at 0x210 -------------------------
	// thumbnails begin immediately after the 0xFF terminator
	let thumb_rel = (PEC_STITCH_START - PEC_FIRST_PART) + enc.bytes.len();
	// `as u16` would silently truncate here and write a thumbnail offset
	// pointing into the middle of the stitch list -- a file that looks
	// well-formed and is not. Refuse it instead.
	if thumb_rel > u16::MAX as usize {
		return Err(PesError::StitchDataTooLong { bytes: enc.bytes.len() });
	}

	pec.extend_from_slice(&0x0000u16.to_le_bytes()); // 0x200
	pec.extend_from_slice(&(thumb_rel as u16).to_le_bytes()); // 0x202
	pec.extend_from_slice(&0x3100u16.to_le_bytes()); // 0x204
	pec.extend_from_slice(&0xF0FFu16.to_le_bytes()); // 0x206
	pec.extend_from_slice(&(enc.width as i16).to_le_bytes()); // 0x208
	pec.extend_from_slice(&(enc.height as i16).to_le_bytes()); // 0x20A
	pec.extend_from_slice(&0x01E0u16.to_le_bytes()); // 0x20C
	pec.extend_from_slice(&0x01B0u16.to_le_bytes()); // 0x20E
	debug_assert_eq!(pec.len(), PEC_STITCH_START);

	pec.extend_from_slice(&enc.bytes); // first record is the positioning jump

	// --- thumbnails: one overall, then one per colour ------------------
	let b = pattern.bounds().ok_or(PesError::Empty)?;
	let shift = |p: &Point| (p.0 - b.min_x, p.1 - b.min_y);
	let all: Vec<Point> = blocks.iter().flat_map(|bl| bl.points.iter().map(shift)).collect();
	pec.extend_from_slice(&render_thumbnail(&all, enc.width, enc.height));
	for bl in &blocks {
		let pts: Vec<Point> = bl.points.iter().map(shift).collect();
		pec.extend_from_slice(&render_thumbnail(&pts, enc.width, enc.height));
	}

	Ok(pec)
}

/// The complete minimal `#PES0001` file as bytes.
///
/// Machines and most third-party software read only the signature, the PEC
/// pointer and the PEC block. PE-Design additionally wants the
/// `CEmbOne`/`CSewSeg` section, which this writer does not emit, so PE-Design
/// may show the design as empty while the machine stitches it correctly.
pub fn pes_bytes(pattern: &Pattern) -> Result<Vec<u8>, PesError> {
	let pec = build_pec(pattern)?;

	let mut out: Vec<u8> = Vec::with_capacity(22 + pec.len());
	out.extend_from_slice(PES_V1_SIG);
	out.extend_from_slice(&22u32.to_le_bytes()); // PEC follows this 22-byte header
	out.extend_from_slice(&1u16.to_le_bytes()); // hoop: non-zero = 130x180 mm
	out.extend_from_slice(&1u16.to_le_bytes()); // use existing design area
	out.extend_from_slice(&1u16.to_le_bytes()); // CSewSeg object count
	out.extend_from_slice(&[0xFF, 0xFF, 0x00, 0x00]); // end-of-header marker
	debug_assert_eq!(out.len(), 22);

	out.extend_from_slice(&pec);
	Ok(out)
}

/// Write a pattern to a `.pes` file. Returns the byte count.
pub fn write_pes(pattern: &Pattern, path: impl AsRef<std::path::Path>) -> std::io::Result<usize> {
	let data = pes_bytes(pattern).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e.to_string()))?;
	std::fs::write(path, &data)?;
	Ok(data.len())
}

// ------------------------------------------------------------------ reader

/// What a parsed file tells us beyond the stitches.
#[derive(Debug, Clone)]
pub struct ParsedPes {
	pub pattern: Pattern,
	pub declared_width: i32,
	pub declared_height: i32,
	pub pec_offset: usize,
	pub thumb_offset: usize,
	pub color_table: Vec<u8>,
}

fn read_coord(buf: &[u8], i: usize) -> Option<(i32, usize, u8)> {
	let b0 = *buf.get(i)?;
	if b0 & 0x80 != 0 {
		let b1 = *buf.get(i + 1)?;
		let mut v = (((b0 & 0x0F) as i32) << 8) | b1 as i32;
		if v > 0x7FF {
			v -= 0x1000;
		}
		Some((v, i + 2, b0 & 0x70))
	} else {
		let v = if b0 <= 0x3F { b0 as i32 } else { b0 as i32 - 0x80 };
		Some((v, i + 1, 0))
	}
}

/// Parse a PES file. Used to verify our own output, and it reads
/// Brother-authored files too.
pub fn read_pes(data: &[u8]) -> Result<ParsedPes, PesError> {
	if data.len() < 22 || &data[0..4] != b"#PES" {
		return Err(PesError::Malformed("not a PES file"));
	}
	let pec_off = u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize;
	if pec_off + PEC_STITCH_START >= data.len() {
		return Err(PesError::Malformed("PEC pointer out of range"));
	}
	let p = &data[pec_off..];

	let ncolm1 = p[0x30];
	let ncol = if ncolm1 == 0xFF { 0 } else { ncolm1 as usize + 1 };
	let colors: Vec<u8> = p[0x31..0x31 + ncol].to_vec();
	let thumb_rel = u16::from_le_bytes(p[0x202..0x204].try_into().unwrap()) as usize;
	let stop = (PEC_FIRST_PART + thumb_rel).min(p.len());
	let width = i16::from_le_bytes(p[0x208..0x20A].try_into().unwrap()) as i32;
	let height = i16::from_le_bytes(p[0x20A..0x20C].try_into().unwrap()) as i32;
	let name = String::from_utf8_lossy(&p[3..19]).trim_end().to_string();

	let mut blocks: Vec<Block> = Vec::new();
	let mut cur: Vec<Point> = Vec::new();
	let mut ci = 0usize;
	let (mut x, mut y) = (0i32, 0i32);
	let mut i = PEC_STITCH_START;

	let color_at = |ci: usize| -> ColorIndex { ColorIndex::new(colors.get(ci).copied().unwrap_or(1)) };

	while i < stop {
		let b = p[i];
		if b == END {
			break;
		}
		if b == STOP {
			if !cur.is_empty() {
				blocks.push(Block::new(core::mem::take(&mut cur), color_at(ci)));
			}
			ci += 1;
			i += 3;
			continue;
		}
		let (dx, ni, fx) = read_coord(p, i).ok_or(PesError::Malformed("truncated stitch"))?;
		let (dy, ni2, fy) = read_coord(p, ni).ok_or(PesError::Malformed("truncated stitch"))?;
		i = ni2;
		x += dx;
		y += dy;
		// Either command ends a run: both lift the needle between regions.
		let is_jump = (fx | fy) & (CMD_JUMP | CMD_TRIM) != 0;
		if is_jump && !cur.is_empty() {
			blocks.push(Block::new(core::mem::take(&mut cur), color_at(ci)));
		}
		cur.push((x, y));
	}
	if !cur.is_empty() {
		blocks.push(Block::new(cur, color_at(ci)));
	}

	Ok(ParsedPes {
		pattern: Pattern { blocks, name },
		declared_width: width,
		declared_height: height,
		pec_offset: pec_off,
		thumb_offset: thumb_rel,
		color_table: colors,
	})
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
	use super::*;

	fn square(cx: i32, cy: i32, r: i32, step: i32) -> Vec<Point> {
		let mut pts = Vec::new();
		let mut x = cx - r;
		while x < cx + r {
			pts.push((x, cy - r));
			x += step;
		}
		let mut y = cy - r;
		while y < cy + r {
			pts.push((cx + r, y));
			y += step;
		}
		let mut x = cx + r;
		while x > cx - r {
			pts.push((x, cy + r));
			x -= step;
		}
		let mut y = cy + r;
		while y > cy - r {
			pts.push((cx - r, y));
			y -= step;
		}
		pts.push((cx - r, cy - r));
		pts
	}

	#[test]
	fn round_half_even_matches_python() {
		// Python: round(0.5)=0, round(1.5)=2, round(2.5)=2, round(-0.5)=0
		assert_eq!(round_half_even(0.5), 0);
		assert_eq!(round_half_even(1.5), 2);
		assert_eq!(round_half_even(2.5), 2);
		assert_eq!(round_half_even(3.5), 4);
		assert_eq!(round_half_even(-0.5), 0);
		assert_eq!(round_half_even(-1.5), -2);
		assert_eq!(round_half_even(-2.5), -2);
		assert_eq!(round_half_even(-3.5), -4);
		assert_eq!(round_half_even(2.4), 2);
		assert_eq!(round_half_even(2.6), 3);
	}

	#[test]
	fn short_form_boundaries() {
		let mut v = Vec::new();
		encode_coord(&mut v, 63, 0);
		assert_eq!(v, vec![63]); // highest short
		v.clear();
		encode_coord(&mut v, -64, 0);
		assert_eq!(v, vec![0x40]); // lowest short
		v.clear();
		encode_coord(&mut v, 64, 0);
		assert_eq!(v.len(), 2); // must go long
		v.clear();
		encode_coord(&mut v, -65, 0);
		assert_eq!(v.len(), 2);
	}

	#[test]
	fn long_form_round_trips() {
		for value in [-2047i32, -1000, -65, 64, 1000, 2047] {
			let mut v = Vec::new();
			encode_coord(&mut v, value, 0);
			let (got, next, _) = read_coord(&v, 0).unwrap();
			assert_eq!(got, value, "value {value}");
			assert_eq!(next, 2);
		}
	}

	#[test]
	fn split_move_respects_limit() {
		for (dx, dy) in [(1500, 1500), (0, 400), (-900, 37), (0, 0)] {
			let steps = split_move(dx, dy, MAX_STITCH);
			assert!(!steps.is_empty());
			for (sx, sy) in &steps {
				assert!(sx.abs() <= MAX_STITCH, "dx step {sx} over limit");
				assert!(sy.abs() <= MAX_STITCH, "dy step {sy} over limit");
			}
			let sum = steps.iter().fold((0, 0), |a, s| (a.0 + s.0, a.1 + s.1));
			assert_eq!(sum, (dx, dy), "steps must sum to the move");
		}
	}

	/// The four properties that hold on every real Brother file measured.
	fn check_invariants(data: &[u8], expect_colors: Option<&[u8]>) {
		let pec_off = u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize;
		let p = &data[pec_off..];
		let ncol = p[0x30] as usize + 1;
		let thumb_rel = u16::from_le_bytes(p[0x202..0x204].try_into().unwrap()) as usize;
		let thumb_abs = PEC_FIRST_PART + thumb_rel;
		let hdr_w = i16::from_le_bytes(p[0x208..0x20A].try_into().unwrap()) as i32;
		let hdr_h = i16::from_le_bytes(p[0x20A..0x20C].try_into().unwrap()) as i32;

		let (mut x, mut y) = (0i32, 0i32);
		let (mut minx, mut miny) = (i32::MAX, i32::MAX);
		let (mut maxx, mut maxy) = (i32::MIN, i32::MIN);
		let mut n_cc = 0usize;
		let mut term_at = None;
		let mut i = PEC_STITCH_START;
		while i < p.len() {
			let b = p[i];
			if b == END {
				term_at = Some(i);
				break;
			}
			if b == STOP {
				n_cc += 1;
				i += 3;
				continue;
			}
			let (dx, ni, _) = read_coord(p, i).unwrap();
			let (dy, ni2, _) = read_coord(p, ni).unwrap();
			i = ni2;
			x += dx;
			y += dy;
			minx = minx.min(x);
			maxx = maxx.max(x);
			miny = miny.min(y);
			maxy = maxy.max(y);
		}

		assert_eq!(n_cc, ncol - 1, "colour changes must equal colours - 1");
		assert_eq!(term_at, Some(thumb_abs - 1), "0xFF terminator must sit immediately before the thumbnails");
		assert_eq!((maxx - minx, maxy - miny), (hdr_w, hdr_h), "bbox vs header");
		assert_eq!((minx, miny), (0, 0), "origin must be (0,0) decoding from 0x210");
		let leftover = p.len() - thumb_abs - THUMB_SIZE * (ncol + 1);
		assert_eq!(leftover, 0, "thumbnail bytes must account for the tail");
		if let Some(want) = expect_colors {
			assert_eq!(&p[0x31..0x31 + ncol], want);
		}
	}

	#[test]
	fn single_colour_file_holds_invariants() {
		let mut pat = Pattern::new("TEST1");
		pat.add(square(500, 500, 300, 20), ColorIndex::nearest([0, 0, 0]));
		let data = pes_bytes(&pat).unwrap();
		assert_eq!(&data[0..8], PES_V1_SIG);
		check_invariants(&data, Some(&[20]));
	}

	/// `as u16` on the thumbnail offset would truncate rather than fail, so a
	/// design past the limit would encode to a file that looks well-formed and
	/// points its thumbnail offset into the middle of the stitch list.
	#[test]
	fn an_over_long_stitch_list_is_refused_not_truncated() {
		// Dense zigzag inside a small area: many stitches, modest extent.
		let mut pattern = Pattern::new("HUGE");
		let pts: Vec<(i32, i32)> = (0..40_000).map(|i| (i % 400, (i % 2) * 40)).collect();
		pattern.add(pts, ColorIndex::new(1));
		match build_pec(&pattern) {
			Err(PesError::StitchDataTooLong { bytes }) => {
				assert!(bytes > u16::MAX as usize - 0x10, "refused at {bytes} bytes");
			}
			Err(other) => panic!("wrong error: {other}"),
			Ok(_) => panic!("a stitch list past the u16 offset limit was accepted"),
		}
	}

	/// The other direction: a design of ordinary size must not trip the guard.
	#[test]
	fn an_ordinary_design_is_nowhere_near_the_limit() {
		let mut pattern = Pattern::new("NORMAL");
		let pts: Vec<(i32, i32)> = (0..4_000).map(|i| (i % 400, (i % 2) * 40)).collect();
		pattern.add(pts, ColorIndex::new(1));
		assert!(build_pec(&pattern).is_ok());
	}

	#[test]
	fn three_colour_file_holds_invariants() {
		let mut pat = Pattern::new("TEST3");
		// Which slot each colour lands in is the palette's business, and the
		// palette's own tests pin that against a Brother-authored file. What
		// this test owns is that the table written to the file is the table
		// that was asked for, so the expectation is derived, not restated.
		let want: Vec<u8> = [[0xEC, 0, 0], [0x0F, 0x75, 0xFF], [0xFF, 0xE6, 0]].iter().map(|c| ColorIndex::nearest(*c).get()).collect();
		for (i, c) in [[0xEC, 0, 0], [0x0F, 0x75, 0xFF], [0xFF, 0xE6, 0]].iter().enumerate() {
			pat.add(square(500, 500, 400 - 150 * i as i32, 20), ColorIndex::nearest(*c));
		}
		let data = pes_bytes(&pat).unwrap();
		check_invariants(&data, Some(&want));
	}

	#[test]
	fn long_moves_are_split_or_jumped() {
		let mut pat = Pattern::new("LONG");
		pat.add(vec![(0, 0), (1500, 1500), (0, 1500), (1500, 0)], ColorIndex::new(20));
		let data = pes_bytes(&pat).unwrap();
		check_invariants(&data, None);

		// no non-jump stitch may exceed 12.7 mm
		let pec_off = u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize;
		let p = &data[pec_off..];
		let mut i = PEC_STITCH_START;
		let mut worst = 0;
		while i < p.len() {
			let b = p[i];
			if b == END {
				break;
			}
			if b == STOP {
				i += 3;
				continue;
			}
			let (dx, ni, fx) = read_coord(p, i).unwrap();
			let (dy, ni2, fy) = read_coord(p, ni).unwrap();
			i = ni2;
			if (fx | fy) & (CMD_JUMP | CMD_TRIM) == 0 {
				worst = worst.max(dx.abs()).max(dy.abs());
			}
		}
		assert!(worst <= MAX_STITCH, "longest non-jump stitch was {worst}");
	}

	/// Brother's own files reserve JUMP for the move at the start and the move
	/// after a colour change -- where the thread is already cut -- and use TRIM
	/// for a move between regions INSIDE one colour, where it must be cut.
	///
	/// Measured on two commercial files before this was written:
	///
	///   505642.pes     5 colour changes, 6 jumps, 15 trims
	///   JP 43134.pes  13 colour changes, 14 jumps, 10 trims
	///
	/// In both, jumps == colour changes + 1, every jump sits at the start or
	/// immediately after a colour change, and no trim ever follows one. Emitting
	/// a jump where a trim belongs leaves the thread uncut, so the machine drags
	/// it across the design instead of snipping -- and it looks like a machine
	/// setting rather than a defect in the file.
	#[test]
	fn a_move_inside_a_colour_is_a_trim_not_a_jump() {
		let mut pat = Pattern::new("TRIMS");
		// Two separated regions inside ONE block, so the gap between them is a
		// within-colour move; then a second colour. Every gap is kept under
		// MAX_LONG (2047) on purpose: split_move turns a longer one into several
		// flagged records, and then counting records stops matching Brother's
		// count of logical moves. Two add() calls of the same colour do NOT
		// merge into one block, which is why both regions go in one call.
		let mut two_regions = square(0, 0, 200, 20);
		two_regions.extend(square(600, 0, 200, 20));
		pat.add(two_regions, ColorIndex::new(5));
		pat.add(square(0, 600, 200, 20), ColorIndex::new(9));

		let enc = encode_stitches(&pat, JUMP_THRESHOLD).expect("encodes");
		let (mut jumps, mut trims, mut colours) = (0usize, 0usize, 0usize);
		let mut jump_after = Vec::new();
		let mut i = 0usize;
		let p = &enc.bytes;
		let mut prev_was_colour = true; // the first record follows nothing
		while i < p.len() {
			if p[i] == END {
				break;
			}
			if p[i] == STOP {
				colours += 1;
				prev_was_colour = true;
				i += 3;
				continue;
			}
			let (_, ni, fx) = read_coord(p, i).expect("coord");
			let (_, ni2, fy) = read_coord(p, ni).expect("coord");
			i = ni2;
			let f = fx | fy;
			if f & CMD_JUMP != 0 {
				jumps += 1;
				jump_after.push(prev_was_colour);
			}
			if f & CMD_TRIM != 0 {
				trims += 1;
			}
			prev_was_colour = false;
		}

		assert_eq!(jumps, colours + 1, "jumps must equal colour changes + 1, as Brother's files do");
		assert!(jump_after.iter().all(|&b| b), "every jump must be the first record or follow a colour change");
		assert!(trims > 0, "the gap between two regions of one colour must emit a TRIM");
	}

	#[test]
	fn geometry_survives_the_round_trip() {
		let mut pat = Pattern::new("TEST3");
		pat.add(square(500, 500, 400, 20), ColorIndex::new(5));
		pat.add(square(500, 500, 250, 20), ColorIndex::new(2));
		pat.add(square(500, 500, 100, 20), ColorIndex::new(13));
		let data = pes_bytes(&pat).unwrap();
		let back = read_pes(&data).unwrap();

		assert_eq!(back.pattern.name, "TEST3", "name preserved");
		assert_eq!(back.color_table, vec![5, 2, 13]);
		assert_eq!((back.declared_width, back.declared_height), (800, 800));

		let b = pat.bounds().unwrap();
		let want: std::collections::HashSet<Point> = pat.blocks.iter().flat_map(|bl| bl.points.iter().map(|p| (p.0 - b.min_x, p.1 - b.min_y))).collect();
		let got: std::collections::HashSet<Point> = back.pattern.blocks.iter().flat_map(|bl| bl.points.iter().copied()).collect();
		let missing: Vec<_> = want.difference(&got).collect();
		assert!(missing.is_empty(), "{} input points missing", missing.len());
	}

	#[test]
	fn empty_pattern_is_an_error() {
		let pat = Pattern::new("EMPTY");
		assert_eq!(pes_bytes(&pat).unwrap_err(), PesError::Empty);
	}

	#[test]
	fn merge_adjacent_same_colour() {
		let mut pat = Pattern::new("M");
		pat.add(vec![(0, 0), (10, 0)], ColorIndex::new(5));
		pat.add(vec![(20, 0), (30, 0)], ColorIndex::new(5));
		pat.add(vec![(40, 0), (50, 0)], ColorIndex::new(2));
		pat.merge_adjacent();
		assert_eq!(pat.blocks.len(), 2);
		assert_eq!(pat.blocks[0].points.len(), 4);
		assert_eq!(pat.color_table(), vec![5, 2]);
	}

	#[test]
	fn name_is_truncated_and_ascii_cleaned() {
		let mut pat = Pattern::new("a-very-long-design-name-indeed");
		pat.add(vec![(0, 0), (100, 100)], ColorIndex::new(20));
		let data = pes_bytes(&pat).unwrap();
		let pec = 22usize;
		assert_eq!(&data[pec..pec + 3], b"LA:");
		assert_eq!(&data[pec + 3..pec + 19], b"a-very-long-desi");
		assert_eq!(data[pec + 0x13], 0x0D);
	}
}
