# Vendored sources

## Bullet Physics 3.25

`bullet3/src` holds three source trees of [Bullet](https://github.com/bulletphysics/bullet3)
as they are at the tag `3.25` (commit `2c204c49e56ed15ec5fcfa71d199ab6d6570b3f5`),
taken from that tag's source archive
(SHA-256 `c45afb6399e3f68036ddb641c6bf6f552bf332d5ab6be62f7e6c54eda05ceb77`):

- `LinearMath`
- `BulletCollision`
- `BulletDynamics`

and the two headers `btBulletCollisionCommon.h` and
`btBulletDynamicsCommon.h`. `bullet3/LICENSE.txt` is Bullet's licence
(zlib) and `bullet3/VERSION` its version file.

The files are not modified. Changes the plugin needs are kept as patch
files under `patches/`, listed here, and applied to the tree in the same
commit that adds them, so that the tree always equals the tag plus the
patches. There are none yet.

`build.rs` compiles the folders it lists (`SOURCES`) with the plugin's C
API (`src/physics/api.cpp`); the rest is there for the headers that name
it.
