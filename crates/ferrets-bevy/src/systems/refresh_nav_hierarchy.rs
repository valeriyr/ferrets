use bevy::prelude::*;

use ferrets_simulation::map::Map;

/// Folds the static footprint changes reported since the last fold into the
/// navigation hierarchy.
pub fn refresh_nav_hierarchy(mut map: ResMut<Map>) {
    map.refresh_hierarchy();
}
