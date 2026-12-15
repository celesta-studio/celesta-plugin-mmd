//! The MMD plugin for Celesta: draws MikuMikuDance models (PMX) as 3D
//! scenes from a process of its own.

pub mod layers;
pub mod motion;
pub mod physics;
pub mod pmd;
pub mod pmx;
mod provider;
pub mod rig;
pub mod scene;
pub mod shadow;
pub mod skeleton;
pub mod textures;
pub mod tracks;

pub use provider::{MmdProvider, PLUGIN};
