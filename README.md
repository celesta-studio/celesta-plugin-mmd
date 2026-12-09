# celesta-plugin-mmd

A [Celesta](https://github.com/celesta-studio/Celesta) plugin that draws
MikuMikuDance models (PMX, PMD) driven by VMD motions, cameras and lights,
and VPD poses.

Work in progress: nothing here is usable yet. So far the repository holds
the physics core (Bullet, vendored, behind a small C API) that the
plugin's physics spikes run on.

## Building

A Rust toolchain and a C++ compiler:

```sh
cargo test
```

## Licence

The plugin is licensed under either of the [MIT licence](LICENSE-MIT) or
the [Apache License 2.0](LICENSE-APACHE), at your option. Bullet, under
`vendor/bullet3`, is under the zlib licence
([`vendor/bullet3/LICENSE.txt`](vendor/bullet3/LICENSE.txt)); see
[`vendor/README.md`](vendor/README.md) for what is vendored.
