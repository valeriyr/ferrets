//! The demo's content loaded at startup (see [`ferrets_demo_content`]).

use bevy::prelude::*;

use ferrets_bevy::content::registry::ContentRegistry;

/// Loads all demo content into the registry, then validates it. Runs at
/// startup; a content error is a bug in the content, so it panics.
pub fn register_all(mut registry: ResMut<ContentRegistry>) {
    *registry = ferrets_demo_content::load().expect("demo content must load");
}
