# brother-pes

Native Brother embroidery (`.pes`) output, in Rust. No dependencies.

The format layer was reverse-engineered from Brother-authored files rather than
from documentation. Where the two public reverse-engineering sources disagree
with those files, the files won; [`src/pes.rs`](src/pes.rs) records each case.
One finding corrects **both** published sources: the stitch list begins at
`PEC+0x210`, not `0x214` -- what they call unknown bytes is an ordinary jump
record positioning the needle.

## Using it

This crate is not on crates.io. Depend on it from git:

```toml
[dependencies]
brother-pes = { git = "https://github.com/jasonjuniper/brother-pes" }
```

Add `rev = "<commit>"` to pin a specific commit; without it Cargo tracks the
default branch and records whatever commit it resolved in your `Cargo.lock`.

## Scope, and why it takes polylines

This crate converts **polylines** to `.pes`. It deliberately does not parse SVG
or flatten curves. An editor that already owns curve maths -- Graphite's
`bezier-rs`, say -- flattens once and hands the result over. A second curve
implementation in here would be a second thing to keep correct, and the one
that goes stale is the one that gets used.

That is also why there are no dependencies: it is meant to be a leaf dependency
of an editor, not a tree.

```rust
use brother_pes::{Design, Shape};

let outline = vec![(0.0, 0.0), (400.0, 0.0), (400.0, 400.0), (0.0, 400.0), (0.0, 0.0)];

let mut design = Design::new("SQUARE");
design.push(Shape::fill(vec![outline.clone()], [0xEC, 0x00, 0x00]));
design.push(Shape::stroke(outline, [0x00, 0x00, 0x00], 15.0));
design.settings.target_width = Some(brother_pes::mm(80.0));

let pattern = design.to_pattern()?;
brother_pes::write_pes(&pattern, "square.pes")?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

All units are 0.1 mm, the unit the format stores. `mm()` and `to_mm()` convert.

## Layout

```
src/palette.rs   Brother's 64-thread chart and nearest-colour matching
src/pes.rs       the format: encoder, writer, and a reader used to verify it
src/stitches.rs  running stitch, satin column, tatami fill, underlay
src/design.rs    shapes -> Pattern, plus pre-flight stats
examples/fixture.rs  encode an explicit point list, for cross-checking
```

## Building on Windows: MAX_PATH

`link.exe` is not long-path aware, and Windows' `LongPathsEnabled` is off by
default. Under a deep checkout the build fails with

```
LINK : fatal error LNK1104: cannot open file '...\out\rustcXXXXXX\linker-arguments'
```

which looks like a missing file and is really a 272-character path against a
260-character limit. The library itself builds fine (an `.rlib` links nothing);
only executables -- tests and examples -- hit it. Point the build output
somewhere short:

```powershell
$env:CARGO_TARGET_DIR = "C:\rt"
cargo test
```

## Verification

```
cargo test
```

35 unit tests and one doc test, all passing, `cargo clippy --all-targets`
clean.

The unit tests assert the four invariants measured on Brother's own files,
derived **before** this encoder existed, so running them against its output is a
real test and not a closed loop:

1. colour-change records equal the declared colour count minus one
2. the `0xFF` terminator sits immediately before the thumbnail section
3. the walked bounding box equals the second header's width and height, with
   origin exactly `(0, 0)` when decoding from `0x210`
4. `(colours + 1) x 228` thumbnail bytes account for the tail exactly

### Cross-checking against the Python implementation

`tests/crosscheck.txt` is an explicit point list; `tests/reference.pes` is what
the (independently verified) Python implementation encodes it to. Both sides
read the same points, so the digitisers -- which do float geometry and may
legitimately differ in the last unit -- are out of the comparison and only the
encoder is under test.

```powershell
cargo run --example fixture -- tests\crosscheck.txt tests\rust.pes
fc.exe /b tests\rust.pes tests\reference.pes
```

Measured result: **1,515 bytes, sha256 `8b2878863913a8f9`, identical on both
sides.**

The fixture is built to exercise one trap in particular. **Python's `round()` is
half-to-even; Rust's `f64::round` is half-away-from-zero.** A 2049-unit move
splits into two steps of 1024.5, so Python emits `1024, 1025` and naive Rust
would emit `1025, 1024`. Same length, same stitch count, same preview, different
bytes -- and every later delta shifts. `pes::round_half_even` exists for this,
and the fixture proves the case is reached rather than merely asserted.

Reverting that function to `v.round()` changes **exactly two bytes**, at `0x241`
and `0x245`, while the length, the stitch count and the reported dimensions all
stay the same -- so the comparison has been shown to catch the thing it exists
to catch, not merely to pass.

### What porting found

Rewriting against a second set of tests surfaced a bug the Python suite had
missed: `shrink_ring` offset the underlay **outward**, so the stitching meant to
stabilise the fabric *under* a fill was laid outside the fill's edge instead
(measured: a 0-400 shape produced an underlay spanning -5.66 to 405.66, in both
winding directions). Nothing in the stitch count or the file structure shows
this -- there was simply no underlay test. Both implementations are fixed, and
both suites now assert containment for either winding.

## Thread charts

The format stores a 1-based index into the machine's built-in table, so a `.pes`
can never carry "Isacord 1704". What a chart changes is which **real** thread a
colour is matched to, and therefore what the operator is told to load; the index
written is then the built-in slot nearest that thread.

```rust
use brother_pes::chart::{BundledChart, thread_list, thread_list_text};

let chart = BundledChart::Isacord.load();
let list = thread_list(&[[0xE3, 0x1B, 0x23]], Some(&chart));
print!("{}", thread_list_text("PATCH", &list, Some(&chart)));
# Ok::<(), Box<dyn std::error::Error>>(())
```

```
  #  thread                           machine slot
  1  1704     Candy Apple              5 Red
```

`ThreadChart::from_gpl` reads any GIMP palette, the format Inkscape and
Ink/Stitch already use, so a chart of the spools you actually own works the same
way. Six charts are compiled in for hosts with no filesystem, such as
WebAssembly; see `charts/PROVENANCE.md` for where they came from.

### The built-in table, and how its colours were settled

The table is 61 Brother Embroidery threads plus 3 applique markers, which occupy
slots but are not thread -- the machine pauses at them for placement, and they
are skipped when matching. One is (255, 200, 200), a plausible pale pink, so a
matcher that considered them would answer "stop for applique" to a fill colour.

A `.pes` stores indices, so most files cannot confirm a colour table. A v4+ file
can: `505642.pes` carries true RGB triples for the six threads it uses, and all
six match this table exactly. An earlier version of this crate had 59 of its 64
RGB values wrong -- right names, right order, wrong colours -- and those six are
what caught it.

## Pull compensation

Satin pulls the cloth in along the stitch axis, so a column sews out narrower
than it was drawn. `Settings::pull_compensation` is the width added back, in
0.1 mm units, spread half to each side. It defaults to 0.2 mm, the figure
commercial software ships for stabilised woven; knits pull harder and want
more.

Three properties are deliberate, and each is pinned by a test:

* **Absolute, not a percentage.** The pull on a 1 mm detail is about the same
  as on a 9 mm bar, so a percentage would under-correct the fine work.
* **It does not scale with the design.** The same cloth is lost whether the
  piece finishes at 20 mm or 200 mm, so compensation is added after scaling.
  This is the one that fails silently: scaled compensation looks right at 1:1,
  which is the size that gets eyeballed.
* **It never changes the kind of stitch.** Satin-versus-running-stitch is
  decided on the drawn width, before compensation, and the result is clamped
  to `satin_max_width`. Widening a column cannot quietly turn it into a run.

Setting it to zero reproduces the uncompensated geometry exactly.

### What it does to the size solve

A requested `target_width` is the size of the finished *stitching*, and
compensation makes that relationship affine rather than proportional:

```
extent(scale) = scale * geometry + pull_compensation
```

A single ratio correction assumes a line through the origin, so it lands short
by very nearly that constant -- 0.2 mm, every time, which is the whole of the
default. The solve therefore measures two points and fits the actual line:
across 15 combinations of size and compensation it now lands exactly, bar one
case a single 0.1 mm grid unit out.

Fills **are** compensated, as of this change, by the same number. Correcting a
fill means offsetting its boundary outward, and the vertex-bisector offset used
for underlay is not fit for it: that one moves each vertex along its bisector,
so the EDGE only travels `amount * sin(theta / 2)` -- 0.707 of the request on a
square, 0.866 on a hexagon, nearly all of it on a many-sided disc. A setting
that means a different thing on every shape, and never agrees with the satin
compensation applied beside it, is not a setting anyone can use.

`compensate_rings` therefore does a true perpendicular offset: each EDGE moves
along its own outward normal and adjacent offset edges are intersected for the
new vertex, so the distance is exactly right on any shape. Sharp corners are
mitred up to 4x the offset distance and **bevelled** past that, because the
spike an unlimited mitre throws at a near-zero angle is unbounded.

Which rings grow and which shrink is decided by **nesting, not winding**: under
`fill-rule: evenodd` a hole may be wound the same way as the ring enclosing it,
and reading the shoelace sign would then punch the hole wider instead of
narrower. Each ring is also checked afterwards and reverted **on its own** if
the offset inverted it or moved its area the wrong way -- an uncompensated fill
sews slightly narrow, where a ring that crossed over itself sews as garbage.

### The one hard size limit

PEC addresses its thumbnail section with a **u16 relative to 0x200**, so the
encoded stitch list cannot be longer than 65,535 bytes -- roughly 33,000
stitches. Past that, `pes_bytes` returns `PesError::StitchDataTooLong` rather
than writing a file.

This matters more than the number suggests. The offset was being written with
`as u16`, which truncates instead of failing, so an over-long design encoded
to a file that passed every structural check while pointing its thumbnail
offset into the middle of its own stitch list. Nothing in the format marks that
as wrong; the machine would simply read stitches as a picture.

It is reached by a design that is both large and densely filled, well past any
hoop -- the Jurassic Park artwork at its full declared size of 661 mm produces
1.65 MB of stitch data. The fix is a smaller finished size or wider fill
spacing, and the error says so.

## What this does not do

* **Pull compensation is a flat amount, not a fabric model.** One number widens
  satin and grows fills across the whole design. A commercial digitiser models
  push and pull per fabric, per stitch type and per direction -- pull is
  strongest across the stitch and weakest along it, and this does not know the
  difference. The default suits stabilised woven; knits pull harder, so **test
  on scrap**.
* **Nothing here has been sewn.** Output agrees with Brother's own files on
  every invariant measured, which is not the same as a stitch-out.
* **PE-Design may show the design as empty.** This writer emits the minimal
  header machines read, not the `CEmbOne`/`CSewSeg` section PE-Design wants.
  Machines stitch it correctly either way.
* **The inward offset used for underlay is still crude** -- vertices move along
  their angle bisector -- and can self-intersect on deeply concave shapes. Pull
  compensation no longer uses it (see above), but the underlay inset does, where
  the figure is already documented as an upper bound. Moving the underlay onto
  `offset_ring` would change existing output and wants a stitch-out first.
* Only `#PES0001` is written. The reader also handles `#PES0050`.

## Licence

**GPL-3.0-or-later.** See `LICENSE`.

The crate's own code would have been happy under a permissive licence, and an
earlier draft declared `MIT OR Apache-2.0`. It does not, because `charts/`
carries five GIMP palettes taken from [Ink/Stitch](https://github.com/inkstitch/inkstitch),
whose per-file headers read "Licensed under the GNU GPL version 3.0 or later".
Shipping those inside a permissively licensed crate would have relicensed data
this crate did not author, so the crate takes the charts' terms instead. See
`charts/PROVENANCE.md`.

The practical consequence is worth stating plainly: **this crate cannot be a
dependency of a permissively licensed project.** That was its original design
goal, and the goal lost to the licence. Anyone needing a permissive build
should drop `charts/` and the `BundledChart` vendor variants and load charts at
runtime with `ThreadChart::from_gpl`, which the parser supports and which is
how a user points at their own spools in any case.
