# celesta-plugin-mmd

A [Celesta](https://github.com/celesta-studio/Celesta) plugin that draws
MikuMikuDance models (PMX 2.0 and 2.1, PMD) driven by VMD motions, cameras
and lights, and VPD poses, with their physics.

Work in progress. It needs Celesta 0.12.0-beta.1 or a later 0.12 release,
the first with custom vertex attributes, morph targets for UVs, deformers,
and the shared 3D space.

## Using it

```tsx
import { Composition } from '@celesta.studio/react';
import { Mmd } from '@celesta-plugin/celesta-studio.mmd';

export default function Root() {
  return (
    <Composition width={1920} height={1080} fps={30} durationInFrames={3000}>
      <Mmd src="./model/model.pmx" motion="./dance.vmd" cameraMotion="./camera.vmd" />
    </Composition>
  );
}
```

The model's textures are read from the folder it is in, as it came. A
model's terms of use are in the files that came with it: the plugin shows
the model's comment as a notice when it opens one, and enforces nothing.

### `<Mmd>`

| Prop | |
| --- | --- |
| `src` | The model: a `.pmx` or `.pmd` file. |
| `width`, `height` | The layer's size in pixels, 1920 by 1080 by default. Inside a `<Scene3D>` the space sets it. |
| `pose` | A `.vpd` pose, under the motions. |
| `motion` | One `.vmd`, played from the sequence's start at 30 frames a second. |
| `motions` | Several: `{ src, from?, loop?, fadeIn? }`, in frames of the sequence. Each plays from its `from` on and never ends (its last keyframe holds, or it loops). Where they overlap, a later one replaces the bones and morphs it has keyframes for and leaves the rest, so a body, a face, and a lip-sync motion combine. `fadeIn` blends what it replaces into it. |
| `tracks` | Keyframed turns (`pitch`, `yaw`, `roll`, in degrees) and moves (`x`, `y`, `z`, in MikuMikuDance's units) of bones by name, on top of the motions. The physics follows them. |
| `bones` | Bones set by hand for this frame: `{ translation?, rotation? }` by name. The physics does not see them. |
| `morphs` | Morphs set by hand, by name, from 0 to 1. They win over everything else. |
| `mouth`, `lipSync`, `mouthSmoothing` | The mouth, as `<Vrm>` takes it: a vowel shape, vowel weights, or a lip-sync track. Sets the morphs `あ`, `い`, `う`, `え`, `お` (`vowelMorphs` names others). |
| `blink` | Seeded automatic blinks on the morph `まばたき` (`blinkMorph` names another). Off by default, since a dance's motion usually blinks itself. |
| `cameraMotion` | A `.vmd` with a camera's motion, and a light's if it has one. |
| `camera` | A framing (`'full'`, the default: the whole model from the front; `'bust'`; `'face'`) or a camera of its own, `{ position, target, fov? }`, in metres with +Y up and the model facing +Z. It can change by the frame, and wins over `cameraMotion`. |
| `light` | `{ direction, color? }` in place of MikuMikuDance's own light, or of `cameraMotion`'s. |
| `selfShadow` | A model drawn alone shadows itself. Inside a `<Scene3D>` the space's `shadows` decides. |
| `physics` | `false` leaves hair and skirts unsimulated. |

Give the same `motions` and `tracks` on every frame: the physics runs from
the sequence's start under them, and starts over when they change. `bones`
and `morphs` are for values that change by the frame. A track's keyframes
are `{ frame, value, easing? }`: a positive `yaw` turns a bone to the
model's right, `pitch` lifts it to look up, and `roll` tilts its top
toward the model's right.

A talking character needs no motion: a pose, `tracks`, `mouth`, and
`blink` over the physics.

### In a shared 3D space

Inside a `<Scene3D>`, `<Mmd>` is a member of the space: it is drawn with
the space's other members (other models, `<Vrm>` avatars) through the
space's camera and under its lights, and takes the members' placement
props. `<MmdCamera src="./camera.vmd" />` is a member that draws nothing
and offers the space a VMD's camera and light. With the space's `shadows`
on, models shadow themselves and each other as MikuMikuDance's self-shadow
does, by each material's own flags.

```tsx
<Scene3D width={1080} height={1920} shadows>
  <MmdCamera src="./camera.vmd" />
  <Mmd src="./a/a.pmx" motion="./a.vmd" />
  <Mmd src="./b/b.pmx" motion="./b.vmd" />
</Scene3D>
```

## What it does, and does not yet

- Skinning: BDEF1, 2, and 4, SDEF (a deformer), QDEF as BDEF4.
- Bones: IK, append (付与), fixed and local axes, deform layers, and the
  bones that follow the physics.
- Morphs: vertex, UV, bone, material (colours, the edge, and the tints of
  the texture, the sphere map, and the toon ramp), and group.
- Motions: bone and morph keyframes, and the keyframes that switch a
  bone's IK off and hide the model.
- Shading: MikuMikuDance's own, in its colours: texture, sphere map, toon
  ramp, specular, edges, and self-shadow.
- Physics: Bullet 3.25 at 60 steps a second from the sequence's start, the
  same for a frame however it is reached.

Not yet: additional UVs 2 to 4; flip and impulse morphs; soft bodies; a
VMD's self-shadow keyframes; `fadeIn` easings.

None of this has been compared with MikuMikuDance itself yet. The shading
follows MikuMikuEffect's `full.fx`; where a compatible player was read for
how something works, it is a guide and not the reference.

## Building

A Rust toolchain, a C++ compiler (for Bullet), and Node.js and pnpm (the
versions `mise.toml` pins). The plugin is built with
[`@celesta.studio/plugin-build`](https://www.npmjs.com/package/@celesta.studio/plugin-build),
which builds the program with Cargo, type-checks the component module
(`js/src/index.ts`) against the `react` and `@celesta.studio/*` packages
`package.json` installs and bundles it, and writes the manifest from
`plugin.json`:

```sh
pnpm install
pnpm build
```

It writes the plugin directory to `dist/celesta-studio.mmd`, which Celesta
loads from `--plugin-dir dist`, `CELESTA_PLUGIN_PATH`, or a folder added in
the app's Plugins tab:

```sh
celesta export --react demo.tsx still.png --frame 0 --plugin-dir dist
```

The manifest's `celesta` range is the one `plugin.json` gives. The build
fails unless it includes the version of `@celesta.studio/plugin-build` and
the `celesta-plugin` crate `Cargo.lock` holds, so move the three together.

On Windows (MSVC), `.cargo/config.toml` links the C and C++ runtimes
statically, so the plugin needs no Visual C++ Redistributable. Local Cargo
settings, such as a `[patch.crates-io]` onto a Celesta checkout's crates,
go in another file under `.cargo/` (it is git-ignored), passed with
`cargo --config .cargo/local.toml`.

## Tests

```sh
cargo test
cargo clippy --all-targets -- -D warnings
pnpm test
```

`pnpm test` type-checks the component module and runs its tests.

Models, motions, and textures are not part of this repository and must not
be committed to it: the tests build what they read themselves.

## Releases

CI (`.github/workflows/ci.yml`) lints and tests the plugin and builds it for
`linux-x86_64`, `macos-aarch64`, and `windows-x86_64`.

A release is a tag `v<version>`, where the version is the one `Cargo.toml`,
`plugin.json`, and `package.json` all give. `.github/workflows/release.yml`
then builds every target, attaches the downloads to a GitHub release, and,
when the repository variable `REGISTRY_PUBLISH` is `true`, attests the
registry archives and publishes them to registry.celesta.studio with
[`celesta-studio/publish-plugin-action`](https://github.com/celesta-studio/publish-plugin-action).
The registry takes them from that workflow because this repository and
`release.yml` are registered there for `celesta-studio.mmd` (Trusted
Publishing), so keep the file's name.

The plugin's version is its own, apart from Celesta's: bump it in the three
files and `Cargo.lock` together.

## Licence

The plugin is licensed under either of the [MIT licence](LICENSE-MIT) or
the [Apache License 2.0](LICENSE-APACHE), at your option. It includes work
of others, which [`NOTICE`](NOTICE) lists:

- Bullet, under `vendor/bullet3`, is under the zlib licence
  ([`vendor/bullet3/LICENSE.txt`](vendor/bullet3/LICENSE.txt)); see
  [`vendor/README.md`](vendor/README.md) for what is vendored. Some of the
  Bullet sources the program is built from carry code of others: from
  libccd, under the BSD 3-clause licence
  ([`LICENSE-libccd`](LICENSE-libccd)); from Discregrid, under the MIT
  licence ([`LICENSE-discregrid`](LICENSE-discregrid)); and from Christer
  Ericson's book *Real-Time Collision Detection*, whose credit `NOTICE`
  gives.
- The inverse kinematics and the appended transforms (付与) in
  `src/skeleton.rs` are ported from
  [saba](https://github.com/benikabocha/saba), under the MIT licence
  ([`LICENSE-saba`](LICENSE-saba)).
- The shared toon ramps are MikuMikuDance's, under its terms of use (its
  `readme.txt`), which `NOTICE` sums up; the PNG files are three.js's
  encodings of them, under the MIT licence
  ([`LICENSE-three.js`](LICENSE-three.js)). See
  [`src/toons/README.md`](src/toons/README.md).

So the plugin as distributed is
`(MIT OR Apache-2.0) AND MIT AND Zlib AND BSD-3-Clause AND LicenseRef-MikuMikuDance`,
as `plugin.json` gives it, with `licenseRefs` naming the last. The plugin
directory ships these files under `licenses/`, and the license texts of the
other crates its program is built from, under `licenses/rust/`, with the
list in `licenses/rust-packages.json`.
