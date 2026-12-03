//! The demo's AI brains, authored in Lua: one per race, each read with a
//! shared chassis, and one for the boss's fortress. The brains use integer
//! arithmetic and iterate only the view's ordered arrays.

/// The chassis every race brain runs on, after the undefined-name guard: pure
/// helpers plus the economy, build, research, and attack routines. Prepended
/// to each brain, so its locals are in scope for the race's `define_ai`.
/// Routines that spend take a mutable `budget` table (`gold`, `wood`,
/// `supply`) so one think never over-commits the stockpile.
pub(crate) const COMMON: &str = concat!(undefined_names_fail!(), include_str!("lua/ai/common.lua"));

/// The human brain: peasant economy, training camps, then the blacksmith for the
/// iron weapons upgrade and the mortars it unlocks, then a bunker a pair of
/// archers mans for base defense; a medic walks with every few archers,
/// archers burn energy on battle focus when a foe is in reach, and war drums
/// sound as a wave marches.
pub(crate) const HUMAN: &str = include_str!("lua/ai/human.lua");

/// The orc brain: peon economy, war camp, then the pig farm the frenzy ritual
/// waits on; shamans join the grunts once the ritual is in (they require it)
/// and mend the wounded, grunts buy frenzy with their own blood when a foe is
/// at the gates, peons crawl into a pig farm while raiders are near and come
/// back out to work once they leave, and war drums sound as a wave marches.
pub(crate) const ORC: &str = include_str!("lua/ai/orc.lua");

/// The swarm brain: larvae grown into drones while the worker line is short
/// and into an overlord whenever headroom runs dry, then drones spent on the
/// spawning pit that unlocks the swarmling and a tumor to walk the creep
/// outward; once the pit stands the hatchery grows into a hive and larvae
/// into swarmlings, a swarmling in four cocoons into a ravager, and the swarm
/// musters and marches as a wave.
pub(crate) const SWARM: &str = include_str!("lua/ai/swarm.lua");

/// The conclave brain: probe economy, a pylon for headroom and a gateway in
/// the nexus's own power, the probes placing each site and leaving it to warp
/// in on its own; a photon cannon guards the base once the army is fed, and
/// zealots muster and march as a wave.
pub(crate) const CONCLAVE: &str = include_str!("lua/ai/conclave.lua");

/// The elf brain: an entangled mine over the nearest gold mine first, wisps
/// drifting round its rim and sitting in the trees, and wisps spent on the
/// ancient of war the huntresses come from, a moon well whenever headroom runs
/// dry, then a protector; huntresses muster and march as a wave. Nothing
/// uproots: the walking forms are the player's to try.
pub(crate) const ELVES: &str = include_str!("lua/ai/elves.lua");

/// The terran brain: a refinery over the nearest seam — without one no SCV
/// draws gold at all — then a barracks for marines, depots for headroom, a
/// factory, and a tech lab docked to it so the factory may train tanks;
/// a comsat station on the command center, and marines with a tank per few of
/// them marching as a wave. It builds its annexes from the buildings that hold
/// their docks, and never lifts off: the flying forms are the player's to try.
pub(crate) const TERRAN: &str = include_str!("lua/ai/terran.lua");

/// The undead brain: a haunted mine over the nearest seam first — no acolyte
/// draws gold without one — then a crypt for ghouls, ziggurats for headroom,
/// a graveyard, and the temple its necromancers come from. Ghouls cut the wood
/// and make the wave; necromancers walk with it and raise whatever bodies the
/// fighting leaves, anyone's, through the fog they see by.
pub(crate) const UNDEAD: &str = include_str!("lua/ai/undead.lua");

/// The fortress brain, after the undefined-name guard, for the environment
/// slot holding the lake. Thinks once a second: keeps the fleet manned from
/// the fortress and shells the nearest enemy within aggro range with every
/// idle ship. Ships never wander — an unreachable or out-of-range target
/// simply leaves them guarding the lake.
pub const FORTRESS: &str = concat!(undefined_names_fail!(), include_str!("lua/ai/fortress.lua"));
