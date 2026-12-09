//! The MMD plugin's process: Celesta starts it and talks to it over stdin
//! and stdout (see `celesta_plugin::protocol`).

use celesta_plugin_mmd::{MmdProvider, PLUGIN};

fn main() {
    if let Err(error) = celesta_plugin::serve(
        &mut MmdProvider::default(),
        PLUGIN,
        env!("CARGO_PKG_VERSION"),
    ) {
        eprintln!("celesta-plugin-mmd: {error}");
        std::process::exit(1);
    }
}
