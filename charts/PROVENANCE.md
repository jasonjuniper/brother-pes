# Where these charts came from, and under what terms

Each `.gpl` here is a GIMP palette listing a thread vendor's part numbers, names
and colours. They were taken from [Ink/Stitch](https://github.com/inkstitch/inkstitch)
(`palettes/`), commit `2064db6f818bef4a091608af4bbb6ee2d00920f7`, unmodified
apart from being renamed.

**Ink/Stitch is licensed GPL-3.0.** The data itself is a vendor's published
product list -- part numbers and the colours of real spools -- which is factual
rather than authored, and Ink/Stitch's own palettes are likewise derived from the
vendors' charts. That is the basis on which these files are included here.

## How this was settled

It was open for a while, because the files were copied from a GPL-3.0 project
into a crate that declared `MIT OR Apache-2.0`. **It was settled by relicensing
the crate, not by reasoning about the data.** `brother-pes` is now
GPL-3.0-or-later -- matching Ink/Stitch's own per-file grant of "version 3.0 or
later" -- so the charts travel under the terms they arrived with, and the
question of whether a vendor's product list is authored content no longer has
to be answered at all.

That has a cost, and it is the crate's original design goal: a GPL crate cannot
be a dependency of a permissively licensed project, which is exactly what this
was built to be for Graphite. Anyone who needs that build should drop these
files and the `BundledChart` vendor variants and load `.gpl` at runtime via
`ThreadChart::from_gpl`, which the parser already supports and which is how a
user points at their own spools in any case.

Note that the crate's built-in tables -- the 64-colour machine palette in
`palette.rs` and the 61 threads in `ThreadChart::builtin()` -- were transcribed
from `brother-embroidery.gpl` and so share this origin. The relicensing covers
them too.

## Independent corroboration

`brother-embroidery.gpl` is not taken on trust. Six of its entries are confirmed
against a Brother-authored file: `505642.pes` carries true RGB triples in its
v4+ addendum for the six threads it uses, and all six match this chart exactly.
Those six are also what fixed 59 wrong values in the crate's built-in table.

| chart | threads |
| --- | --- |
| `isacord-polyester.gpl` | 398 |
| `madeira-polyneon.gpl` | 349 |
| `madeira-rayon.gpl` | 357 |
| `brother-embroidery.gpl` | 61 |
| `brother-country.gpl` | 61 |
