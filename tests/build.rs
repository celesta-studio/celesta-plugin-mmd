//! The vendored Bullet compiles and links on this target.

#[test]
fn bullet_links() {
    assert_eq!(celesta_plugin_mmd::physics::bullet_version(), 325);
}
