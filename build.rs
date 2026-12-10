//! Compiles the vendored Bullet (`vendor/bullet3`, see `vendor/README.md`)
//! and the plugin's C API over it (`src/physics/api.cpp`) into one static
//! library.
//!
//! The flags keep a run reproducible on one machine and build: no
//! floating-point contraction (a fused multiply-add where the source has a
//! multiply and an add), and no fast-math.

use std::path::{Path, PathBuf};

/// The parts of Bullet the plugin uses. The rest of the three vendored
/// trees (vehicles, characters, multibodies, GImpact, the MLCP solvers) is
/// there for the headers that name it and is not compiled.
const SOURCES: [&str; 7] = [
    "LinearMath",
    "BulletCollision/BroadphaseCollision",
    "BulletCollision/CollisionDispatch",
    "BulletCollision/CollisionShapes",
    "BulletCollision/NarrowPhaseCollision",
    "BulletDynamics/ConstraintSolver",
    "BulletDynamics/Dynamics",
];

fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(folder)
        .unwrap_or_else(|error| panic!("{}: {error}", folder.display()))
        .map(|entry| entry.expect("a directory entry").path())
        .collect();
    // The order objects are archived in is the order they are listed in.
    entries.sort();
    for path in entries {
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "cpp") {
            found.push(path);
        }
    }
}

fn main() {
    let bullet = Path::new("vendor/bullet3/src");
    let mut files = Vec::new();
    for folder in SOURCES {
        sources(&bullet.join(folder), &mut files);
    }
    files.push(PathBuf::from("src/physics/api.cpp"));

    let mut build = cc::Build::new();
    build
        .cpp(true)
        .include(bullet)
        .include("src/physics")
        .warnings(false)
        .files(&files);
    // C++14 is the oldest MSVC offers (it has no C++11 mode); the others
    // take C++11, which is all Bullet and the C API need.
    if build.get_compiler().is_like_msvc() {
        build.std("c++14").flag("/fp:precise").flag("/EHsc");
    } else {
        build
            .std("c++11")
            .flag("-ffp-contract=off")
            .flag("-fno-fast-math");
    }
    build.compile("celesta_mmd_physics");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=vendor/bullet3");
    println!("cargo:rerun-if-changed=src/physics/api.cpp");
    println!("cargo:rerun-if-changed=src/physics/api.h");
}
