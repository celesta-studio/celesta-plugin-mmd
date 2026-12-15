# What the plugin's output was compared with

MikuMikuDance itself is the only reference. Its own renders were compared
on 2026-12-10, below. Two other things were looked at the same day:
MikuMikuEffect's `full.fx` and a compatible player. What differs from
those two is a question to answer against MikuMikuDance, not something to
change toward them.

## MikuMikuDance v9.32 (x64), the same frames side by side

Five models at MikuMikuDance's default camera (centre (0, 10, 0),
distance 45, a field of view of 30°) and default light, at 1920×1080 with
its defaults: anti-aliasing on, mipmaps (anisotropic filter) on, an edge
thickness of 1.0. MikuMikuEffect was not installed. Its PNG export leaves
the background transparent; the comparison ignores alpha.

The same, within a few levels of 255 on a surface and a mean difference
of 0.3 to 0.5 % of the frame:

- **The colours of a surface**: the base colour, the texture, the toon
  ramp, and sphere maps that multiply or add, on all five models. That
  includes the two the compatible player drew differently (a model with
  no diffuse colour, and one that relies on added sphere maps): the plugin
  agrees with MikuMikuDance there.
- **Bones and IK**: the pose of a dance frame with the physics off.
- **The framing**, to the half pixel Direct3D 9 puts between them.
- **Mipmaps**: MikuMikuDance has them on by default, as the plugin does.
- **Physics, against the AVI export.** MikuMikuDance's AVI export renders
  frame by frame without a clock, and is what a video is made with. At
  frame 400 of a dance its long hair is swept along the move, as the
  plugin's is. The export does not repeat exactly either: two exports of
  the same frames differ in the hair by about as much as the plugin
  differs from either (a mean difference of 0.8 % of the frame between
  two exports, 1.2 to 1.4 % between the plugin and an export, at a
  quarter of the size). An export at 60 frames a second differs from one
  at 30 by as much again. So the plugin is within MikuMikuDance's own
  spread there; nothing finer can be said from stills.

Changed to follow it:

- **An edge's width.** The plugin's edges were about half as wide as
  MikuMikuDance's. They were measured again at three camera distances,
  two fields of view, and three canvas sizes. At 1920×1080 MikuMikuDance's
  edges are one to two pixels wide, too thin to tell one width from
  another half again as large; at 3840×2160 they can be measured, and the
  plugin's now match there (about 1.5 times what they first were). Both
  keep an edge's width on screen at any distance. Whether
  MikuMikuDance's edges grow with the canvas exactly as the plugin's do
  is not settled by these renders.

- **Shading at the vertices.** MikuMikuDance works out where a sphere
  map is read, how far a surface faces the light, and (without
  self-shadow) the specular highlight at the vertices, and interpolates
  them, as `full.fx` does. The plugin worked each out at the pixel from
  the renormalised normal, which drew a bright line wherever a model's
  normals turn sharply between two vertices (down the middle of a face,
  under an eye, along the lips) and a harder highlight on a coarse mesh.
  It now does as MikuMikuDance does, through a material's
  `material_varyings`; a back face is shaded as its front is, too. On six
  of eight frames the mean difference from MikuMikuDance fell (by 5 to
  10 %), and the lines are gone; with self-shadow the highlight stays per
  pixel, which is what MikuMikuDance's self-shadow frames show.

Different, and not yet changed:

- **Physics, against real-time playback only.** MikuMikuDance played in
  real time to a late frame of a dance (400, 900) leaves long hair hanging
  nearly straight, where the plugin's is swept along the move. Real-time
  playback is not a reference, though: three runs of the same steps to the
  same frame differ from each other in the hair and the skirt.
- **Self-shadow acne.** On one model the two agree closely. On
  MikuMikuDance's bundled model MikuMikuDance darkens most of the hair
  where the plugin lights it, but not as a cast shadow: it is a mottle of
  a surface shadowing itself, from a coarse shadow map and the very small
  margin in `full.fx`'s shadow term (`max(Δz, 0) × 1500 − 0.3`). Changing
  MikuMikuDance's shadow range from 8000 to 9500 changes the shadowed
  area by about 4 % in either mode, so the map's reach is not the cause.
  Following it would mean `full.fx`'s term on Celesta's map and
  MikuMikuDance's projection, which is not known; the plugin does not
  follow it, as a fault of the reference rather than its look.

## MikuMikuEffect's `full.fx` (ver2.0), read line by line

`full.fx` is MikuMikuEffect's own reproduction of MikuMikuDance's shading.
The copy read was found in a collection of effects, not taken from
MikuMikuEffect's own archive, so it is "a `full.fx` ver2.0" and not
verified as the file that ships.

The material (`src/mmd.wgsl`) follows it in: the base colour (`saturate`
of the diffuse times the light plus the ambient), the texture, the sphere
map (multiplied, added, or read with the additional UV), the toon ramp
read at `(0, 0.5 − 0.5·N·L)` and clamped, specular added after the ramp,
and with a shadow map `lerp(shadowColor, color, comp)`, where a surface
with a ramp limits `comp` by `saturate(N·L × 3)` and a surface without one
does not.

Changed to follow it: a sphere map's alpha multiplies the surface's; and
specular is added whatever its power (the file has no test of the power).
The models at hand draw the same either way.

Where the plugin still differs, each a question:

- **Material morphs of the texture and the sphere map.** The file applies
  them in its self-shadow pass only; the plugin applies them in both. The
  file has no value for a toon ramp's tint at all; the plugin's follows a
  compatible player.
- **The shadowed colour's ramp.** The file multiplies by `MaterialToon`
  (`TOONCOLOR`), a colour MikuMikuDance gives it. The plugin uses the
  ramp's last row, which is a guess at what that colour is.
- **How soft a shadow's edge is.** The file computes it from the depth
  difference (`1 − saturate(max(Δz, 0) × 1500 − 0.3)`, or `× 8000 × v` in
  the other mode). The plugin takes Celesta's own shadow filter.
- **Outside the shadow map**, the file returns the colour with neither
  shadow nor ramp. The plugin's map always holds the model.
- **A translucent surface in shadow** gets alpha 0.5 in the file
  (`transp`). The plugin does not do this.
- **Mipmaps.** The file's samplers ask for them on the texture and the
  sphere map. Whether MikuMikuDance's textures have them is not known; the
  plugin's do, which softens fine lines on a small model.

## babylon-mmd 1.3.0, the same frames side by side

Seven models at rest and three frames of a dance, through the same camera
and with the physics run in fixed steps from the start, drawn by both.

The same in both: the framing, the skinning and the pose at every frame
looked at (so the bones, IK, and appended turns), the morphs the motion
keys, the edges, and the draw order.

Different, each a question:

- **Brightness of a material with no diffuse colour.** A model whose
  materials are diffuse 0 and ambient 1 is drawn bright by the plugin and
  half as bright by babylon-mmd, which multiplies the ambient by a scene
  ambient of 0.5 where `full.fx` adds it whole. The plugin follows
  `full.fx`.
- **Added sphere maps.** babylon-mmd multiplies what a sphere map adds by
  the light and the ramp before adding it, and the hair of models that
  rely on one comes out more saturated and darker than the plugin's. The
  plugin adds it before the ramp, as `full.fx` does.
- **Hair under a fast move.** At one of the three frames the long hair
  hangs differently: further behind in the plugin, swept further along
  the move in babylon-mmd. At the other two it agrees. Both step Bullet
  at 1/60 s; what differs in the set-up has not been looked for.
- **Fine lines at a distance**: sharper in babylon-mmd, softer in the
  plugin (mipmaps, as above).
- **Rigid bodies that follow no bone** (the skirts of two PMD models):
  babylon-mmd warns that it leaves them unmapped; the plugin's handling of
  them has not been compared.
