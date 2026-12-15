//! `api.h`, as Rust sees it.

use std::ffi::c_int;

/// `CMMD_STATE_FLOATS`.
pub(super) const STATE_FLOATS: usize = 26;

#[repr(C)]
pub(super) struct CmmdWorld {
    _private: [u8; 0],
}

unsafe extern "C" {
    pub(super) fn cmmd_bullet_version() -> c_int;
    pub(super) fn cmmd_world_new() -> *mut CmmdWorld;
    pub(super) fn cmmd_world_free(world: *mut CmmdWorld);
    pub(super) fn cmmd_world_add_body(
        world: *mut CmmdWorld,
        shape: c_int,
        size: *const f32,
        mass: f32,
        transform: *const f32,
        group: c_int,
        mask: c_int,
        linear_damping: f32,
        angular_damping: f32,
        restitution: f32,
        friction: f32,
        kinematic: c_int,
    );
    pub(super) fn cmmd_world_add_spring(
        world: *mut CmmdWorld,
        a: c_int,
        b: c_int,
        frame: *const f32,
        limits: *const f32,
        stiffness: *const f32,
    );
    pub(super) fn cmmd_world_set_kinematic(
        world: *mut CmmdWorld,
        body: c_int,
        transform: *const f32,
    );
    pub(super) fn cmmd_world_step(world: *mut CmmdWorld, seconds: f32);
    pub(super) fn cmmd_world_get_state(world: *const CmmdWorld, body: c_int, state: *mut f32);
    pub(super) fn cmmd_world_set_state(world: *mut CmmdWorld, body: c_int, state: *const f32);
    pub(super) fn cmmd_world_contacts(
        world: *const CmmdWorld,
        contacts: *mut u8,
        capacity: c_int,
    ) -> c_int;
    pub(super) fn cmmd_world_set_contacts(
        world: *mut CmmdWorld,
        contacts: *const u8,
        bytes: c_int,
    ) -> c_int;
}
