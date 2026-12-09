//! Rigid-body physics: Bullet, vendored and compiled with the plugin
//! (`build.rs`), behind a C API of the plugin's own (`api.h`).

mod ffi;
mod stepper;
mod world;
pub mod worlds;

pub use stepper::{CHECKPOINT_STEPS, Checkpoint, Stepper};
pub use world::{
    BodyDesc, BodyId, BodyState, Contacts, PhysicsError, STATE_FLOATS, Shape, SpringDesc,
    Transform, World,
};

/// The version of the Bullet the plugin was built with: 325 for 3.25.
pub fn bullet_version() -> i32 {
    // SAFETY: takes nothing and reads a constant.
    unsafe { ffi::cmmd_bullet_version() }
}
