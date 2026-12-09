# What the plugin's output was compared with

Nothing here has been compared with MikuMikuDance itself, which is the
only reference. Two other things were looked at, on 2026-12-10, and what
differs from them is a question to answer against MikuMikuDance, not
something to change toward them.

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
