# see.finux.tech

`index.html` is a single static page with no external requests: an animation of seven
nodes producing FrostNoise (a direct port of `witness::FrostNoise` in
`crates/qoin-consensus`, same output for the same seed) that merges into the FrostWave
(40 Hz FrostSync, then the seed-chosen carrier with 4.00, 7.83 and 10.10 or 11.11 Hz
right-ear offsets, then FrostSync again).

Everything is simulated in the browser. It reads no chain data, and frequencies are
slowed down for the eye. Tap anywhere to pause.

It is not deployed. Any static host works, for example Cloudflare Pages with this
folder as the output directory.
