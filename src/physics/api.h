// The plugin's C API over the vendored Bullet: what `src/physics` calls.
// Every function is `extern "C"` and takes and returns plain data. A
// transform is seven floats: the position, then the rotation as a
// quaternion (x, y, z, w). Bodies are named by the order they were added
// in, from 0. Nothing here checks its arguments: `world.rs` does.
#ifndef CELESTA_MMD_PHYSICS_API_H
#define CELESTA_MMD_PHYSICS_API_H

#ifdef __cplusplus
extern "C" {
#endif

// Bullet's version, as `btGetVersion` gives it: 325 for 3.25.
int cmmd_bullet_version(void);

typedef struct cmmd_world cmmd_world;

// The floats of `cmmd_world_get_state`: the world transform, the
// transform Bullet interpolates from (a kinematic body's velocity is taken
// from it at the next step), the linear and angular velocity, and the
// two velocities Bullet interpolates with.
#define CMMD_STATE_FLOATS 26

// A world under MMD's gravity, (0, -98, 0), with nothing in it.
cmmd_world* cmmd_world_new(void);
void cmmd_world_free(cmmd_world* world);

// `shape`: 0 a sphere of radius `size[0]`; 1 a box of half extents
// `size`; 2 a capsule along Y of radius `size[0]` and height `size[1]`.
// A kinematic body has mass 0 and is moved by `cmmd_world_set_kinematic`.
// `group` and `mask` are Bullet's collision filter bits.
void cmmd_world_add_body(cmmd_world* world, int shape, const float size[3], float mass,
                         const float transform[7], int group, int mask, float linear_damping,
                         float angular_damping, float restitution, float friction, int kinematic);

// A six-degree-of-freedom spring between bodies `a` and `b`, at `frame`
// in the world, where the bodies are now. `limits`: the linear lower and
// upper, then the angular lower and upper, three each. `stiffness`: three
// linear, three angular; an axis with 0 has no spring.
void cmmd_world_add_spring(cmmd_world* world, int a, int b, const float frame[7],
                           const float limits[12], const float stiffness[6]);

void cmmd_world_set_kinematic(cmmd_world* world, int body, const float transform[7]);

// Exactly one step of `seconds`.
void cmmd_world_step(cmmd_world* world, float seconds);

void cmmd_world_get_state(const cmmd_world* world, int body, float state[CMMD_STATE_FLOATS]);
void cmmd_world_set_state(cmmd_world* world, int body, const float state[CMMD_STATE_FLOATS]);

#ifdef __cplusplus
}
#endif

#endif
