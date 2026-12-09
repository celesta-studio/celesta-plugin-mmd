// The plugin's C API over the vendored Bullet: what `src/physics` calls.
// Every function is `extern "C"` and takes and returns plain data.
#ifndef CELESTA_MMD_PHYSICS_API_H
#define CELESTA_MMD_PHYSICS_API_H

#ifdef __cplusplus
extern "C" {
#endif

// Bullet's version, as `btGetVersion` gives it: 325 for 3.25.
int cmmd_bullet_version(void);

#ifdef __cplusplus
}
#endif

#endif
