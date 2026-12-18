//! Announcements built as the engine makes them.

use ferrets_bevy::{
    content::skills::SkillId,
    simulation::{command::SkillTarget, events::SimulationEvent, simulation_id::SimulationId},
};

/// The announcement of `caster`'s cast of `skill` landing on `target`.
pub fn skill_cast_event(
    caster: SimulationId,
    target: SkillTarget,
    skill: SkillId,
) -> SimulationEvent {
    SimulationEvent::SkillCast {
        caster,
        target,
        skill,
    }
}
