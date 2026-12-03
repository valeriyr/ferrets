//! The demo content's races: each one's brain and starting base.

use crate::brains;

/// A race of the demo content.
pub struct Race {
    /// The race's name, as its content defines it.
    pub name: &'static str,
    /// The race's own `define_ai`, run on the shared chassis.
    brain: &'static str,
    /// The hall raised on the player's start cell.
    pub hall: &'static str,
    /// The worker placed beside the hall.
    pub worker: &'static str,
}

impl Race {
    /// The brain source the race's AI slots load: the shared chassis, then
    /// the race's own `define_ai`.
    pub fn brain(&self) -> String {
        format!("{}\n{}", brains::COMMON, self.brain)
    }
}

/// Every race of the demo content.
const ALL: [Race; 7] = [
    Race {
        name: "human",
        brain: brains::HUMAN,
        hall: "town_hall",
        worker: "peasant",
    },
    Race {
        name: "orc",
        brain: brains::ORC,
        hall: "great_hall",
        worker: "peon",
    },
    Race {
        name: "swarm",
        brain: brains::SWARM,
        hall: "hatchery",
        worker: "drone",
    },
    Race {
        name: "conclave",
        brain: brains::CONCLAVE,
        hall: "nexus",
        worker: "probe",
    },
    Race {
        name: "elves",
        brain: brains::ELVES,
        hall: "tree_of_life",
        worker: "wisp",
    },
    Race {
        name: "terran",
        brain: brains::TERRAN,
        hall: "command_center",
        worker: "scv",
    },
    Race {
        name: "undead",
        brain: brains::UNDEAD,
        hall: "necropolis",
        worker: "acolyte",
    },
];

/// The names of every race of the demo content.
pub fn names() -> impl Iterator<Item = &'static str> {
    ALL.iter().map(|race| race.name)
}

/// The race named `name`, if the demo content has one.
pub fn by_name(name: &str) -> Option<&'static Race> {
    ALL.iter().find(|race| race.name == name)
}
