//! Rigid-body physics: Bullet, vendored and compiled with the plugin
//! (`build.rs`), behind a C API of the plugin's own (`api.h`).

mod ffi {
    unsafe extern "C" {
        pub(super) fn cmmd_bullet_version() -> std::ffi::c_int;
    }
}

/// The version of the Bullet the plugin was built with: 325 for 3.25.
pub fn bullet_version() -> i32 {
    // SAFETY: takes nothing and reads a constant.
    unsafe { ffi::cmmd_bullet_version() }
}
