//! Player commands the suites send.

use ferrets_bevy::{
    content::{research::ResearchId, skills::SkillId},
    geometry::cell_pos::CellPos,
    simulation::{
        command::{PlayerCommand, SelectMode, SkillCasterRef, SkillTarget},
        components::stance::Stance,
        order::AttackTarget,
        simulation_id::SimulationId,
    },
};

/// The command selecting `id` alone.
pub fn select(id: SimulationId) -> PlayerCommand {
    PlayerCommand::SelectById {
        id,
        mode: SelectMode::Replace,
    }
}

/// The command selecting every one of `ids`, in place of the selection.
pub fn select_all(ids: Vec<SimulationId>) -> PlayerCommand {
    PlayerCommand::SelectByIds {
        ids,
        mode: SelectMode::Replace,
    }
}

/// The command setting the selection's stance.
pub fn set_stance(stance: Stance) -> PlayerCommand {
    PlayerCommand::SetStance { stance }
}

/// The command moving the selection to the middle of cell `(x, y)`, after its
/// current orders or in place of them as `flush` says.
pub fn move_to(x: u32, y: u32, flush: bool) -> PlayerCommand {
    PlayerCommand::Move {
        target: CellPos::new(x, y).middle(),
        flush,
    }
}

/// The command stopping the selection.
pub fn stop() -> PlayerCommand {
    PlayerCommand::Stop
}

/// The command sending the selection to attack `target`, after its current
/// orders or in place of them as `flush` says.
pub fn attack(target: SimulationId, flush: bool) -> PlayerCommand {
    PlayerCommand::Attack {
        target: AttackTarget::Entity(target),
        flush,
    }
}

/// The command sending the selection to attack the ground at cell `(x, y)`,
/// after its current orders or in place of them as `flush` says.
pub fn attack_cell(x: u32, y: u32, flush: bool) -> PlayerCommand {
    PlayerCommand::Attack {
        target: AttackTarget::Cell(CellPos::new(x, y)),
        flush,
    }
}

/// The command ordering `builder` to raise a `type_name` anchored at cell
/// `(x, y)`, after its current orders or in place of them as `flush` says.
pub fn build(builder: SimulationId, type_name: &str, x: u32, y: u32, flush: bool) -> PlayerCommand {
    PlayerCommand::BuildEntity {
        builder,
        type_name: type_name.to_string(),
        anchor: CellPos::new(x, y),
        flush,
    }
}

/// The command casting the skill `skill` by `caster`, a body of the sending
/// player's that declares it.
pub fn use_skill(caster: SimulationId, skill: SkillId) -> PlayerCommand {
    PlayerCommand::UseSkill {
        skill,
        caster: SkillCasterRef::Entity(caster),
        target: None,
    }
}

/// The command casting `caster`'s skill `skill` at `target`.
pub fn use_skill_on(caster: SimulationId, skill: SkillId, target: SkillTarget) -> PlayerCommand {
    PlayerCommand::UseSkill {
        skill,
        caster: SkillCasterRef::Entity(caster),
        target: Some(target),
    }
}

/// The command casting the player skill `skill` by the sending player.
pub fn use_player_skill(skill: SkillId) -> PlayerCommand {
    PlayerCommand::UseSkill {
        skill,
        caster: SkillCasterRef::Player,
        target: None,
    }
}

/// The command training a `type_name` at `trainer`.
pub fn train(trainer: SimulationId, type_name: &str) -> PlayerCommand {
    PlayerCommand::TrainEntity {
        trainer,
        type_name: type_name.to_string(),
    }
}

/// The command dropping the entry in `slot` of `trainer`'s queue.
pub fn cancel_train(trainer: SimulationId, slot: u8) -> PlayerCommand {
    PlayerCommand::CancelTrain { trainer, slot }
}

/// The command starting `research` on `researcher`.
pub fn research(researcher: SimulationId, research: ResearchId) -> PlayerCommand {
    PlayerCommand::StartResearch {
        researcher,
        research,
    }
}

/// The command calling off `research` on `researcher`.
pub fn cancel_research(researcher: SimulationId, research: ResearchId) -> PlayerCommand {
    PlayerCommand::CancelResearch {
        researcher,
        research,
    }
}
