# Physics spikes

The MMD plugin's design chose Bullet, vendored, with one rule for
reproducible frames: every checkpoint is a rebuild of the world, in every
run. Three spikes were to decide whether that holds before the physics is
planned in detail. This note records the first and the third, which need
no model, and what they changed. The second (how it looks on a long-hair
and a skirt model, beside a compatible player) needs the plugin to draw a
model first.

Everything here runs on worlds built from numbers (`src/physics/worlds.rs`):

| World | What it is |
| --- | --- |
| `hair` | 8 chains of 12 capsules on spring joints under a head that nods and sways |
| `skirt` | A ring of 16 chains of 6, each link tied to its neighbours, around two walking legs |
| `rest` | A box and a capsule lying on a floor |
| `pile` | Two columns of five boxes on a floor |
| `heavy` | 300 bodies on about 600 joints: the size of a physics-heavy model |

## Spike 1: exact resume

**Passed** on macOS arm64 (Apple clang 21, Rust 1.98), the one machine it
has run on. Linux and Windows run it in CI once the repository is pushed.

`tests/resume.rs`, over `hair`, `skirt`, and `pile` at 1/60 s:

- 3,000 steps straight through equal the same run resumed from the
  checkpoints at steps 30, 900, 1,470, and 2,970, compared at steps 1,500
  and 3,000 as bytes of every body's state.
- A checkpoint written to a file by one process and resumed by another
  (`spike-resume`) gives the bytes a third run gets straight through.
- Steps asked for out of order (2,000, then 500, then 2,000 again) give
  the same bytes as asked for in order.
- A kinematic body that moves at every step is exact across a boundary.

How it is made to hold (`src/physics/stepper.rs`):

- Every 30 steps the world is thrown away and built again from its
  description, the bodies' states are set, and the contact points are
  set. An uninterrupted run does this too, so a resumed run is the same
  computation, not an approximation of it.
- A body's state is 26 floats: its transform, the transform Bullet
  interpolates from (a kinematic body's velocity is taken from it), and
  its velocities.
- One fixed step per call, the scalar row solver, deterministic pair
  order, no floating-point contraction, no fast-math (`build.rs`,
  `src/physics/api.cpp`).

### What the spike changed: checkpoints carry the contact points

The design assumed Bullet's contact cache could not be saved, and that
dropping it at every boundary would cost little. The second half was
wrong for bodies that rest on each other, which hair on shoulders and a
skirt on legs do all the time.

`cargo run --release --example boundary` prints, for each world, the
largest distance any body moves in one step after the world has settled
(MMD units; one is about 8 cm). With only the bodies' states carried over
a boundary:

| World, step | Step after a boundary | Other steps | Never rebuilt |
| --- | --- | --- | --- |
| `rest`, 1/60 s | 0.0144 | 0.0031 | 0.00001 |
| `rest`, 1/120 s | 0.0036 | 0.0007 | 0.00001 |
| `pile`, 1/120 s | 0.197 | 0.191 | 0.0034 |

A resting body sank about a millimetre twice a second and was pushed
back, and a stack that stands when the world is never rebuilt fell over.
The cause was not the lost impulses alone: one collision pass finds only
some of a pair's contact points (two of a box's four, one of a lying
capsule's), where Bullet gathers them over several steps.

So a checkpoint now also holds Bullet's own contact points, with their
impulses, and the rebuilt world takes them in place of the ones its first
pass finds (`cmmd_world_contacts`, `cmmd_world_set_contacts`). With that:

| World, step | Step after a boundary | Other steps | Never rebuilt |
| --- | --- | --- | --- |
| `rest`, 1/60 s | 0.00000 | 0.00001 | 0.00001 |
| `rest`, 1/120 s | 0.00000 | 0.00000 | 0.00001 |
| `pile`, 1/120 s | 0.0035 | 0.0038 | 0.0034 |

Resumed runs still equal uninterrupted ones bit for bit: both set the
same points from the same checkpoint.

What is still not carried: the broadphase's pairs and their order, and
the order the solver takes constraints in. In `hair` and `skirt` the step
after a boundary is no larger than any other (0.25 against 0.29, 0.14
against 0.24 at 1/60 s), but a run with rebuilds and a run without drift
apart as any two runs of a chaotic system do: by up to 0.4 of a unit
(`hair`) and 0.7 (`skirt`) over 50 seconds. Whether that drift, or
anything at the boundaries, can be seen is spike 2's question.

Two things to know about the contact bytes:

- They are Bullet's `btManifoldPoint` copied as it lies in memory, so a
  checkpoint is read only by the program that wrote it, built the same
  way. That is enough for the plugin, whose checkpoints live in its own
  process. Bytes that are padding in that struct are whatever they were.
- `pile` at 1/60 s falls over with rebuilds and without them: the stack
  itself is not stable at that step. It is in the tests only to show that
  nothing ends up under the floor.

## Spike 3: cost

Not measured yet. `cargo run --release --bin spike-cost` prints, for each
world at 1/60 and 1/120 s, the median and 99th-percentile time of a step,
the time a rebuild at a boundary adds, and the size of a checkpoint. CI
runs it on Linux, macOS, and Windows runners and the table is in the
job's log; the numbers go here from there, with the runner they came
from. A hosted runner's timings are rough: they bound the work budget,
they are not a benchmark.

## Not done here

- **babylon-mmd's correction to the six-degree-of-freedom spring** is not
  applied yet. It changes how springs behave, not whether a run repeats.
- **PMX 2.1's other joint kinds**, and collision shapes beyond spheres,
  boxes, and capsules: the three shapes are all PMX has.
- **Spike 2**, after the plugin draws a model.
