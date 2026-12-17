# Shared toon textures

`toon01.png` to `toon10.png` are the pixels of MikuMikuDance's own
`toon01.bmp` to `toon10.bmp`: the ten 32×32 toon ramps a model may name
by number instead of bringing its own. They are part of MikuMikuDance
(by Yu Higuchi), which every model that names them assumes is there.
Their pixels equal those of `Data/toon01.bmp` to `Data/toon10.bmp` in
MikuMikuDance 9.32 (x64), as downloaded from its home,
<https://sites.google.com/view/vpvp/>: the same RGB at every texel, fully
opaque.

They are under MikuMikuDance's terms of use, in its `readme.txt`, not
under the plugin's licences; [`NOTICE`](../../NOTICE) sums those terms up,
and `plugin.json` names them as `LicenseRef-MikuMikuDance`.

The files here are the PNG encodings three.js carries in its MMD loader
(`DEFAULT_TOON_TEXTURES`, release r160, entries 1 to 10; entry 0 is
`toon00`), which hold the same pixels, byte for byte. three.js is under the
MIT licence, whose text is [`LICENSE-three.js`](../../LICENSE-three.js);
[`NOTICE`](../../NOTICE) names both origins, and the plugin ships both
files.
