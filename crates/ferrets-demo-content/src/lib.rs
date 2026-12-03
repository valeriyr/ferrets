//! The demo's content: the races, their units and buildings and the
//! environment's types, authored in Lua, one file per race; the AI brains,
//! the races' starting bases, the maps, the scenarios and the ruleset.
//!
//! Times are in ticks (20 Hz).

/// The Lua line that makes reading a global nobody defined raise an error
/// naming it, where it would otherwise read as nil.
macro_rules! undefined_names_fail {
    () => {
        "setmetatable(_G, { __index = function(_, name) \
        error(\"undefined name '\" .. tostring(name) .. \"'\", 2) end })\n"
    };
}

pub mod brains;
pub mod maps;
pub mod race;
pub mod ruleset;
pub mod scenarios;

use ferrets_bevy::{
    content::registry::ContentRegistry,
    script::{self, engine::lua::LuaEngine},
};

/// The precedence every ordinary mover of the demo's content ranks at, the
/// Lua `DEFAULT_PRECEDENCE` the content's files read.
pub const DEFAULT_PRECEDENCE: u32 = 5;

/// Every content Lua file, in the order they are read as one script: the
/// prelude first, then the environment, the boss's fortress, the creatures
/// that live on the map, and the races. A file comes after every file whose
/// names it reads: the swarm (`creep`, `NOT_ON_CREEP`) before the conclave and
/// the elves, the undead (`blight`, `NOT_ON_BLIGHT`) before the elves.
const FILES: [&str; 11] = [
    include_str!("lua/content/prelude.lua"),
    include_str!("lua/content/environment.lua"),
    include_str!("lua/content/fortress.lua"),
    include_str!("lua/content/creatures.lua"),
    include_str!("lua/content/human.lua"),
    include_str!("lua/content/orc.lua"),
    include_str!("lua/content/swarm.lua"),
    include_str!("lua/content/conclave.lua"),
    include_str!("lua/content/undead.lua"),
    include_str!("lua/content/elves.lua"),
    include_str!("lua/content/terran.lua"),
];

/// Loads the content into a validated registry.
pub fn load() -> script::Result<ContentRegistry> {
    script::content::load(&LuaEngine, &source())
}

/// The content as one Lua script: reading an undefined name made an error,
/// [`DEFAULT_PRECEDENCE`] declared, then the [`FILES`] in order.
fn source() -> String {
    let mut source = String::from(undefined_names_fail!());
    source.push_str(&format!(
        "local DEFAULT_PRECEDENCE = {DEFAULT_PRECEDENCE}\n"
    ));
    for file in FILES {
        source.push_str(file);
        source.push('\n');
    }
    source
}
