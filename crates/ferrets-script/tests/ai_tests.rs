//! The AI runtime: scripts declare a brain with `define_ai`, observe integer
//! snapshots, and return command tables that round-trip to player commands;
//! malformed scripts and results surface as errors rather than panics.

mod utils;

use ferrets_content::{
    annex::{AloneConduct, AnnexClaim, AnnexLife, AnnexWork},
    build::BuilderAttendance,
    coverage::Coverage,
    domain::DomainDef,
    entity_modifiers::EntityModifiers,
    entity_stats::EntityStatId,
    entity_type_def::EntityTypeDef,
    kinds::Kinds,
    layer::LayerLevel,
    location::{Occupancy, Solidity},
    player_buffs::PlayerBuffDef,
    pool::{Pool, PoolInitial},
    pool_def::PoolId,
    price::{self, Price},
    quantity::Quantity,
    registry::ContentRegistry,
    relation::Relations,
    requirement::{Bound, Requirement, Threshold},
    research::{ResearchDef, ResearchId},
    skills::{
        Casting, EntityCastEffect, PaymentPoint, PlayerCastEffect, Reach, Recipient, SkillCaster,
        SkillDef, Whom,
    },
    stack_rule::StackRule,
    stats::{EntityModifier, ModifierOp},
    terrains::Terrains,
    work::{CrewLimit, WorkPresence},
};
use ferrets_geometry::{cell_pos::CellPos, cell_rect::CellRect, cell_size::CellSize};
use ferrets_math::{FixedI64, FixedU64, fixed_urect::FixedURect, fixed_uvec2::FixedUVec2};
use ferrets_script::{
    ai::{
        AiRuntime,
        view::{
            content::{AttackView, ContentView, EntityContentView, MorphView},
            game::{EntityView, GameView, RemainsView, Whereabouts},
        },
    },
    content,
    engine::{ScriptEngine, lua::LuaEngine},
    error::ScriptError,
};
use ferrets_simulation::{
    command::{PlayerCommand, SelectMode, SkillCasterRef, SkillTarget},
    components::{rally::RallyTarget, stance::Stance},
    movement_model::MovementModel,
    order::AttackTarget,
    session::{ai_detection::AiDetection, ai_vision::AiVision},
    simulation_id::SimulationId,
};

//
// ─── Round-trip ─────────────────────────────────────────────────────────────
//

#[test]
fn think_returns_commands_as_player_commands() {
    let source = ai_script(
        r#"function(state, view)
            return {
                { kind = "select", id = 7 },
                { kind = "select_area", x1 = 1, y1 = 2, x2 = 3, y2 = 4 },
                { kind = "move", x = 5, y = 6 },
                { kind = "attack", target = 8, flush = false },
                { kind = "send", target = 9 },
                { kind = "train", trainer = 10, type_name = "peasant" },
                { kind = "build", builder = 11, type_name = "barracks", x = 12, y = 13 },
                { kind = "rally", entity = 14, x = 15, y = 16 },
                { kind = "rally", entity = 17, target = 18 },
                { kind = "rally", entity = 19 },
                { kind = "attack_move", x = 20, y = 21 },
                { kind = "patrol", x = 22, y = 23, flush = false },
                { kind = "guard", target = 24 },
                { kind = "stance", stance = "stand_ground" },
                { kind = "morph", type_name = "gryphon_aloft", flush = false },
                { kind = "cancel_build", site = 25 },
                { kind = "stop" },
            }
        end"#,
    );
    let mut runtime = load_ai(&source, &empty_content()).expect("load ai");

    let commands = runtime.think(&empty_view()).expect("think");

    assert_eq!(
        commands,
        vec![
            PlayerCommand::SelectById {
                id: SimulationId(7),
                mode: SelectMode::Replace,
            },
            PlayerCommand::SelectByRect {
                rect: FixedURect::from_corners(
                    FixedUVec2::from(CellPos::new(1, 2)),
                    FixedUVec2::from(CellPos::new(4, 5)),
                ),
                mode: SelectMode::Replace,
            },
            PlayerCommand::Move {
                target: utils::point("5.5", "6.5"),
                flush: true,
            },
            PlayerCommand::Attack {
                target: AttackTarget::Entity(SimulationId(8)),
                flush: false,
            },
            PlayerCommand::SendToEntity {
                target: SimulationId(9),
                flush: true,
            },
            PlayerCommand::TrainEntity {
                trainer: SimulationId(10),
                type_name: "peasant".to_string(),
            },
            PlayerCommand::BuildEntity {
                builder: SimulationId(11),
                type_name: "barracks".to_string(),
                anchor: CellPos::new(12, 13),
                flush: true,
            },
            PlayerCommand::SetRallyPoint {
                entity: SimulationId(14),
                target: Some(RallyTarget::Position(utils::point("15.5", "16.5"))),
            },
            PlayerCommand::SetRallyPoint {
                entity: SimulationId(17),
                target: Some(RallyTarget::Entity(SimulationId(18))),
            },
            PlayerCommand::SetRallyPoint {
                entity: SimulationId(19),
                target: None,
            },
            PlayerCommand::AttackMove {
                target: utils::point("20.5", "21.5"),
                flush: true,
            },
            PlayerCommand::Patrol {
                target: utils::point("22.5", "23.5"),
                flush: false,
            },
            PlayerCommand::Guard {
                target: SimulationId(24),
                flush: true,
            },
            PlayerCommand::SetStance {
                stance: Stance::StandGround,
            },
            PlayerCommand::Morph {
                type_name: "gryphon_aloft".to_string(),
                flush: false,
            },
            PlayerCommand::CancelBuild {
                site: SimulationId(25),
            },
            PlayerCommand::Stop,
        ]
    );
}

#[test]
fn research_command_resolves_name_to_handle() {
    let source = ai_script(
        r#"function(state, view)
            return { { kind = "research", researcher = 5, research = "smithing" } }
        end"#,
    );
    let (content, smithing) = research_content();
    let mut runtime = load_ai(&source, &content).expect("load ai");

    let commands = runtime.think(&empty_view()).expect("think");

    assert_eq!(
        commands,
        vec![PlayerCommand::StartResearch {
            researcher: SimulationId(5),
            research: smithing,
        }]
    );
}

#[test]
fn unknown_research_name_is_command_error() {
    let source = ai_script(
        r#"function(state, view)
            return { { kind = "research", researcher = 5, research = "alchemy" } }
        end"#,
    );
    let mut runtime = load_ai(&source, &empty_content()).expect("load ai");

    let error = runtime.think(&empty_view()).expect_err("must fail");

    assert!(
        matches!(&error, ScriptError::CommandError(m) if m.contains("unknown research 'alchemy'")),
        "got {error:?}"
    );
}

#[test]
fn use_skill_command_resolves_name_and_caster() {
    let source = ai_script(
        r#"function(state, view)
            return {
                { kind = "use_skill", skill = "battle_focus", caster = 12 },
                { kind = "use_skill", skill = "second_wind", caster = 9, target = 4 },
                { kind = "use_skill", skill = "war_drums", caster = "player" },
            }
        end"#,
    );
    let (content, _) = research_content();
    let skill_id = |name: &str| {
        content
            .skills
            .iter()
            .find(|skill| skill.name == name)
            .expect("skill listed")
            .id
    };
    let mut runtime = load_ai(&source, &content).expect("load ai");

    let commands = runtime.think(&empty_view()).expect("think");

    assert_eq!(
        commands,
        vec![
            PlayerCommand::UseSkill {
                skill: skill_id("battle_focus"),
                caster: SkillCasterRef::Entity(SimulationId(12)),
                target: None,
            },
            PlayerCommand::UseSkill {
                skill: skill_id("second_wind"),
                caster: SkillCasterRef::Entity(SimulationId(9)),
                target: Some(SkillTarget::Entity(SimulationId(4))),
            },
            PlayerCommand::UseSkill {
                skill: skill_id("war_drums"),
                caster: SkillCasterRef::Player,
                target: None,
            },
        ]
    );
}

#[test]
fn unknown_skill_name_is_command_error() {
    let source = ai_script(
        r#"function(state, view)
            return { { kind = "use_skill", skill = "meteor", caster = 5 } }
        end"#,
    );
    let mut runtime = load_ai(&source, &empty_content()).expect("load ai");

    let error = runtime.think(&empty_view()).expect_err("must fail");

    assert!(
        matches!(&error, ScriptError::CommandError(m) if m.contains("unknown skill 'meteor'")),
        "got {error:?}"
    );
}

#[test]
fn use_skill_without_caster_is_command_error() {
    let source = ai_script(
        r#"function(state, view)
            return { { kind = "use_skill", skill = "war_drums" } }
        end"#,
    );
    let (content, _) = research_content();
    let mut runtime = load_ai(&source, &content).expect("load ai");

    let error = runtime.think(&empty_view()).expect_err("must fail");

    assert!(
        matches!(&error, ScriptError::CommandError(m) if m.contains("field 'caster': missing")),
        "got {error:?}"
    );
}

#[test]
fn scripts_read_skill_catalogue() {
    let source = ai_script(
        r#"function(state, view)
            local focus = content.skills.battle_focus
            if focus.caster ~= "entity" then error("wrong caster") end
            if focus.target ~= "caster" then error("wrong target") end
            if focus.cast ~= "instant" then error("wrong cast") end
            local wind = content.skills.second_wind
            if wind.cast ~= "transient" then
                error("wrong second wind cast")
            end
            if wind.target ~= "standing" then error("wrong second wind target") end
            if #wind.relations ~= 2 or wind.relations[1] ~= "own" or wind.relations[2] ~= "ally" then
                error("wrong second wind relations")
            end
            if focus.relations ~= nil then error("a caster target names no relations") end
            if content.skills.rally_cry.cast ~= "delayed" then
                error("wrong rally cry cast")
            end
            local wanted = focus.requires[1]
            if wanted.kind ~= "research" or wanted.name ~= "smithing" then
                error("wrong requires")
            end
            local drums = content.skills.war_drums
            if drums.caster ~= "player" then error("wrong drums caster") end
            if drums.target ~= nil then error("drums take no target") end
            if drums.cast ~= nil then error("drums take no caster's time") end
            if drums.requires ~= nil then error("drums require nothing") end
            local lab = content.entities.lab
            if lab.skills[1] ~= "battle_focus" then error("wrong lab skills") end
            return {}
        end"#,
    );
    let (content, _) = research_content();
    let mut runtime = load_ai(&source, &content).expect("load ai");

    assert!(runtime.think(&empty_view()).is_ok());
}

#[test]
fn scripts_read_requirement_nodes_and_state_leaves() {
    let source = ai_script(
        r#"function(state, view)
            local outpost = content.entities.outpost
            local either = outpost.requires[1]
            if either.kind ~= "any" or #either.items ~= 2 then error("wrong any") end
            if either.items[1].kind ~= "entity_type" or either.items[1].name ~= "lab" then error("wrong first branch") end
            local both = either.items[2]
            if both.kind ~= "all" or #both.items ~= 11 then error("wrong all") end
            if both.items[1].kind ~= "health" or both.items[1].under_share ~= "0.5" then error("wrong health") end
            if both.items[2].kind ~= "stat" or both.items[2].name ~= "speed" or both.items[2].at_least ~= "1" then error("wrong stat") end
            if both.items[3].kind ~= "idle" then error("wrong idle") end
            if both.items[4].kind ~= "idle_for" or both.items[4].ticks ~= 40 then error("wrong idle_for") end
            if both.items[5].kind ~= "unhurt_for" or both.items[5].ticks ~= 200 then error("wrong unhurt_for") end
            if both.items[6].kind ~= "energy" or both.items[6].under ~= "20" then error("wrong energy") end
            if both.items[7].kind ~= "stat" or both.items[7].at_least_share ~= "1.5" then error("wrong stat share") end
            if both.items[8].kind ~= "risen" then error("wrong risen") end
            if both.items[9].kind ~= "unless" or both.items[9].item.kind ~= "idle" then error("wrong unless") end
            local touching = both.items[10]
            if touching.kind ~= "over" or touching.coverage ~= "any" or #touching.terrains ~= 1 or touching.terrains[1] ~= "land" or #touching.layers ~= 1 or touching.layers[1] ~= "ground" then error("wrong over") end
            local anywhere = both.items[11]
            if anywhere.kind ~= "over" or anywhere.coverage ~= "every" or #anywhere.terrains ~= 2 or anywhere.terrains[1] ~= "land" or anywhere.terrains[2] ~= "water" then error("wrong over any") end
            return {}
        end"#,
    );
    let (content, _) = research_content();
    let mut runtime = load_ai(&source, &content).expect("load ai");
    assert!(runtime.think(&empty_view()).is_ok());
}

#[test]
fn scripts_read_every_named_requirement_kind() {
    let source = ai_script(
        r#"function(state, view)
            local hub = content.entities.hub
            local wanted = {}
            for _, entry in ipairs(hub.requires) do
                wanted[entry.kind] = entry.name
            end
            if wanted.entity_type ~= "lab" then error("wrong entity_type") end
            if wanted.tag ~= "workshop" then error("wrong tag") end
            if wanted.research ~= "smithing" then error("wrong research") end
            if wanted.annexed ~= "relay" then error("wrong annexed") end
            return {}
        end"#,
    );
    let (content, _) = research_content();
    let mut runtime = load_ai(&source, &content).expect("load ai");

    assert!(runtime.think(&empty_view()).is_ok());
}

#[test]
fn scripts_read_research_catalogue_and_state() {
    let source = ai_script(
        r#"function(state, view)
            local smithing = content.researches.smithing
            if smithing.price.gold ~= 30 then error("wrong cost") end
            if smithing.time ~= 200 then error("wrong time") end
            local wanted = smithing.requires[1]
            if wanted.kind ~= "entity_type" or wanted.name ~= "lab" then
                error("wrong requires")
            end
            if view.researched[1] ~= "smithing" then error("wrong researched") end
            if view.researching[1] ~= "tactics" then error("wrong researching") end
            return {}
        end"#,
    );
    let (content, _) = research_content();
    let mut runtime = load_ai(&source, &content).expect("load ai");

    let mut view = empty_view();
    view.researched = vec!["smithing".to_string()];
    view.researching = vec!["tactics".to_string()];

    assert!(runtime.think(&view).is_ok());
}

#[test]
fn returning_nil_or_empty_table_yields_no_commands() {
    let nothing = ai_script("function(state, view) end");
    let empty = ai_script("function(state, view) return {} end");

    let mut from_nil = load_ai(&nothing, &empty_content()).expect("load ai");
    let mut from_empty = load_ai(&empty, &empty_content()).expect("load ai");

    assert!(from_nil.think(&empty_view()).expect("think").is_empty());
    assert!(from_empty.think(&empty_view()).expect("think").is_empty());
}

#[test]
fn accepts_integral_floats_in_command_fields() {
    // Integer division in a script yields floats; whole values must pass.
    let source = ai_script(
        r#"function(state, view)
            return { { kind = "move", x = 10 / 2, y = 0 } }
        end"#,
    );
    let mut runtime = load_ai(&source, &empty_content()).expect("load ai");

    let commands = runtime.think(&empty_view()).expect("think");

    assert_eq!(
        commands,
        vec![PlayerCommand::Move {
            target: utils::point("5.5", "0.5"),
            flush: true,
        }]
    );
}

//
// ─── Persistent state ───────────────────────────────────────────────────────
//

#[test]
fn state_persists_across_think_calls() {
    let mut runtime = load_ai(COUNTER, &empty_content()).expect("load ai");

    let first = runtime.think(&empty_view()).expect("think");
    let second = runtime.think(&empty_view()).expect("think");

    assert_eq!(
        first,
        vec![PlayerCommand::Move {
            target: utils::point("1.5", "0.5"),
            flush: true,
        }]
    );
    assert_eq!(
        second,
        vec![PlayerCommand::Move {
            target: utils::point("2.5", "0.5"),
            flush: true,
        }]
    );
}

#[test]
fn two_runtimes_from_one_script_have_independent_state() {
    let mut first = load_ai(COUNTER, &empty_content()).expect("load ai");
    let mut second = load_ai(COUNTER, &empty_content()).expect("load ai");

    // Advance the first runtime twice; its state (and its globals) must not
    // leak into the second.
    first.think(&empty_view()).expect("think");

    let first_commands = first.think(&empty_view()).expect("think");
    assert_eq!(
        first_commands,
        vec![PlayerCommand::Move {
            target: utils::point("2.5", "0.5"),
            flush: true,
        }]
    );

    let second_commands = second.think(&empty_view()).expect("think");
    assert_eq!(
        second_commands,
        vec![PlayerCommand::Move {
            target: utils::point("1.5", "0.5"),
            flush: true,
        }]
    );
}

//
// ─── Definition contract ────────────────────────────────────────────────────
//

#[test]
fn reports_missing_define_ai_as_ai_error() {
    let Err(error) = load_ai("local x = 1", &empty_content()) else {
        panic!("must reject");
    };

    assert!(
        matches!(&error, ScriptError::AiError(m) if m == "script must call define_ai"),
        "got {error:?}"
    );
}

#[test]
fn reports_second_define_ai_as_ai_error() {
    let source = r#"
        define_ai("first", { period = 1, vision = "filtered", detection = "detectors", think = function() end })
        define_ai("second", { period = 1, vision = "filtered", detection = "detectors", think = function() end })
    "#;

    let Err(error) = load_ai(source, &empty_content()) else {
        panic!("must reject");
    };

    assert!(
        matches!(&error, ScriptError::AiError(m) if m == "define_ai must be called exactly once"),
        "got {error:?}"
    );
}

#[test]
fn accepts_integral_float_period() {
    let source = r#"
        define_ai("divided", { period = 60 / 3, vision = "filtered", detection = "detectors", think = function() end })
    "#;

    let runtime = load_ai(source, &empty_content()).expect("load ai");

    assert_eq!(runtime.period(), 20);
}

#[test]
fn requires_explicit_vision_and_reads_declaration() {
    // No principled default exists, so omitting `vision` is an error rather than
    // a silent guess; a declaration is read back verbatim.
    let missing = r#"
        define_ai("fair", { period = 1, think = function() end })
    "#;
    let filtered = r#"
        define_ai("scout", { period = 1, vision = "filtered", detection = "detectors", think = function() end })
    "#;
    let omniscient = r#"
        define_ai("cheater", { period = 1, vision = "omniscient", detection = "detectors", think = function() end })
    "#;

    let Err(error) = load_ai(missing, &empty_content()) else {
        panic!("must reject a definition with no vision");
    };
    assert!(
        matches!(&error, ScriptError::AiError(m) if m.contains("must declare 'vision'")),
        "got {error:?}"
    );
    assert_eq!(
        load_ai(filtered, &empty_content())
            .expect("load ai")
            .vision(),
        AiVision::Filtered
    );
    assert_eq!(
        load_ai(omniscient, &empty_content())
            .expect("load ai")
            .vision(),
        AiVision::Omniscient
    );
}

#[test]
fn requires_explicit_detection_and_reads_declaration() {
    // As with vision: omitting `detection` is an error, and a declaration is
    // read back verbatim.
    let missing = r#"
        define_ai("blind", { period = 1, vision = "filtered", think = function() end })
    "#;
    let detectors = r#"
        define_ai("honest", { period = 1, vision = "filtered", detection = "detectors", think = function() end })
    "#;
    let everywhere = r#"
        define_ai("piercing", { period = 1, vision = "filtered", detection = "everywhere", think = function() end })
    "#;

    let Err(error) = load_ai(missing, &empty_content()) else {
        panic!("must reject a definition with no detection");
    };
    assert!(
        matches!(&error, ScriptError::AiError(m) if m.contains("must declare 'detection'")),
        "got {error:?}"
    );
    assert_eq!(
        load_ai(detectors, &empty_content())
            .expect("load ai")
            .detection(),
        AiDetection::Detectors
    );
    assert_eq!(
        load_ai(everywhere, &empty_content())
            .expect("load ai")
            .detection(),
        AiDetection::Everywhere
    );
}

#[test]
fn reports_invalid_detection_as_ai_error() {
    let source = r#"
        define_ai("confused", { period = 1, vision = "filtered", detection = "xray", think = function() end })
    "#;

    let Err(error) = load_ai(source, &empty_content()) else {
        panic!("must reject");
    };

    assert!(
        matches!(&error, ScriptError::AiError(m) if m.contains("'detection' must be 'detectors' or 'everywhere'")),
        "got {error:?}"
    );
}

#[test]
fn reports_invalid_vision_as_ai_error() {
    let source = r#"
        define_ai("confused", { period = 1, vision = "wallhack", think = function() end })
    "#;

    let Err(error) = load_ai(source, &empty_content()) else {
        panic!("must reject");
    };

    assert!(
        matches!(&error, ScriptError::AiError(m) if m.contains("'vision' must be 'filtered' or 'omniscient'")),
        "got {error:?}"
    );
}

#[test]
fn reports_invalid_period_as_ai_error() {
    let source = r#"
        define_ai("hasty", { period = 0, think = function() end })
    "#;

    let Err(error) = load_ai(source, &empty_content()) else {
        panic!("must reject");
    };

    assert!(
        matches!(&error, ScriptError::AiError(m) if m.contains("'period' must be a positive integer")),
        "got {error:?}"
    );
}

#[test]
fn reports_non_function_think_as_ai_error() {
    let source = r#"
        define_ai("static", { period = 1, think = 5 })
    "#;

    let Err(error) = load_ai(source, &empty_content()) else {
        panic!("must reject");
    };

    assert!(
        matches!(&error, ScriptError::AiError(m) if m.contains("'think' must be a function")),
        "got {error:?}"
    );
}

#[test]
fn exposes_name_and_period() {
    let source = r#"
        define_ai("named", { period = 20, vision = "filtered", detection = "detectors", think = function() end })
    "#;

    let runtime = load_ai(source, &empty_content()).expect("load ai");

    assert_eq!(runtime.name(), "named");
    assert_eq!(runtime.period(), 20);
}

//
// ─── Command validation ─────────────────────────────────────────────────────
//

#[test]
fn reports_unknown_kind_as_command_error() {
    let error = think_error(r#"return { { kind = "dance" } }"#);

    assert!(
        matches!(&error, ScriptError::CommandError(m) if m == "element 1: unknown kind 'dance'"),
        "got {error:?}"
    );
}

#[test]
fn reports_missing_field_as_command_error() {
    let error = think_error(r#"return { { kind = "train", trainer = 3 } }"#);

    assert!(
        matches!(&error, ScriptError::CommandError(m) if m.contains("field 'type_name'")),
        "got {error:?}"
    );
}

#[test]
fn reports_fractional_number_as_command_error() {
    let error = think_error(r#"return { { kind = "move", x = 1.5, y = 0 } }"#);

    assert!(
        matches!(&error, ScriptError::CommandError(m) if m.contains("1.5 is not a whole number")),
        "got {error:?}"
    );
}

#[test]
fn reports_unknown_stance_as_command_error() {
    let error = think_error(r#"return { { kind = "stance", stance = "berserk" } }"#);

    assert!(
        matches!(&error, ScriptError::CommandError(m) if m == "element 1: field 'stance': unknown stance 'berserk'"),
        "got {error:?}"
    );
}

#[test]
fn reports_rally_with_target_and_cell_as_command_error() {
    let error =
        think_error(r#"return { { kind = "rally", entity = 1, target = 2, x = 3, y = 4 } }"#);

    assert!(
        matches!(&error, ScriptError::CommandError(m) if m == "element 1: rally takes either a target or a cell, not both"),
        "got {error:?}"
    );
}

#[test]
fn reports_rally_with_half_cell_as_command_error() {
    let error = think_error(r#"return { { kind = "rally", entity = 1, x = 3 } }"#);

    assert!(
        matches!(&error, ScriptError::CommandError(m) if m == "element 1: rally cell needs both x and y"),
        "got {error:?}"
    );
}

#[test]
fn malformed_element_fails_whole_batch() {
    // A valid command before the bad one must not survive the batch.
    let source = ai_script(
        r#"function(state, view)
            return { { kind = "stop" }, { kind = "nope" } }
        end"#,
    );
    let mut runtime = load_ai(&source, &empty_content()).expect("load ai");

    let error = runtime.think(&empty_view()).expect_err("must reject");

    assert!(
        matches!(&error, ScriptError::CommandError(m) if m == "element 2: unknown kind 'nope'"),
        "got {error:?}"
    );
}

#[test]
fn returning_non_table_is_command_error() {
    let error = think_error("return 42");

    assert!(
        matches!(&error, ScriptError::CommandError(m) if m.contains("think must return a command array or nil")),
        "got {error:?}"
    );
}

//
// ─── Runtime errors and sandbox ─────────────────────────────────────────────
//

#[test]
fn think_error_surfaces_and_runtime_stays_usable() {
    let source = ai_script(
        r#"function(state, view)
            if view.tick == 1 then error("boom") end
            return {}
        end"#,
    );
    let mut runtime = load_ai(&source, &empty_content()).expect("load ai");

    let error = runtime.think(&view_at_tick(1)).expect_err("must fail");
    let recovered = runtime.think(&view_at_tick(2));

    assert!(
        matches!(&error, ScriptError::EngineError(m) if m.contains("boom")),
        "got {error:?}"
    );
    assert!(recovered.is_ok(), "got {recovered:?}");
}

#[test]
fn ambient_state_stdlib_is_unavailable() {
    let source = ai_script(
        r#"function(state, view)
            if os ~= nil or io ~= nil then error("stdlib leaked") end
            if pcall(math.random) then error("math.random available") end
            if pcall(math.randomseed, 7) then error("math.randomseed available") end
            return {}
        end"#,
    );
    let mut runtime = load_ai(&source, &empty_content()).expect("load ai");

    assert!(runtime.think(&empty_view()).is_ok());
}

//
// ─── Determinism and view shape ─────────────────────────────────────────────
//

#[test]
fn identical_views_produce_identical_command_sequences() {
    let source = ai_script(
        r#"function(state, view)
            state.round = (state.round or 0) + 1
            local commands = {}
            for _, e in ipairs(view.my_entities) do
                if e.footprint ~= nil then
                    local at = e.footprint
                    commands[#commands + 1] = { kind = "select", id = e.id }
                    commands[#commands + 1] = { kind = "move", x = at.x + state.round, y = at.y }
                end
            end
            return commands
        end"#,
    );
    let mut first = load_ai(&source, &empty_content()).expect("load ai");
    let mut second = load_ai(&source, &empty_content()).expect("load ai");

    for tick in 0..3 {
        let view = populated_view(tick);
        let a = first.think(&view).expect("think");
        let b = second.think(&view).expect("think");
        assert_eq!(a, b, "diverged at tick {tick}");
        assert!(!a.is_empty());
    }
}

#[test]
fn scripts_read_view_and_content_tables() {
    let source = ai_script(
        r#"function(state, view)
            if view.race ~= "human" then error("race") end
            if view.map.width ~= 64 then error("map width") end
            local hall = view.my_entities[1]
            if hall.type_name ~= "town_hall" then error("type_name") end
            if hall.health ~= 800 then error("health") end
            if hall.train_queue[1] ~= "peasant" then error("train_queue") end
            if hall.rising then error("rising") end
            if hall.stance ~= nil then error("hall stance") end
            if view.my_entities[2].stance ~= "flee" then error("worker stance") end
            if not view.my_entities[2].concealed then error("worker concealed") end
            if view.my_entities[1].concealed then error("hall concealed") end
            local buffs = view.my_entities[2].buffs
            if #buffs ~= 2 or buffs[1] ~= "shadowmeld" or buffs[2] ~= "on_fire" then error("worker buffs") end
            if #view.my_entities[1].buffs ~= 0 then error("hall buffs") end
            if view.glimpses[1].x ~= 12 or view.glimpses[1].y ~= 9 then error("glimpse") end
            -- The fixture builds a two by two glimpse: a rectangle, not a cell.
            if view.glimpses[1].width ~= 2 or view.glimpses[1].height ~= 2 then
                error("glimpse size")
            end
            if view.glimpses[2] ~= nil then error("one glimpse") end
            -- A listed entity reports the cells it is counted on, as a glimpse
            -- does; one off the map reports none.
            if hall.footprint.x ~= 8 or hall.footprint.y ~= 9
                or hall.footprint.width ~= 3 or hall.footprint.height ~= 2 then
                error("hall footprint")
            end
            if hall.inside ~= nil or hall.untracked ~= nil or hall.hidden then
                error("hall whereabouts")
            end
            local away = view.ally_entities[1]
            if away.untracked.x ~= 20 or away.untracked.y ~= 21
                or away.untracked.width ~= 1 or away.untracked.height ~= 1 then
                error("ally untracked")
            end
            if not away.hidden or away.footprint ~= nil or away.inside ~= nil then
                error("ally whereabouts")
            end
            local worker_view = view.my_entities[2]
            if worker_view.inside ~= 1 or worker_view.footprint ~= nil
                or not worker_view.hidden then
                error("worker inside")
            end
            local mine = view.neutral_entities[1]
            if mine.resource_amount ~= 900 then error("resource_amount") end
            local worker = content.entities.peasant
            if worker.price[1].kind ~= "gold" then error("cost kind") end
            if worker.train_time ~= 40 then error("train_time") end
            if not worker.can_move then error("can_move") end
            if worker.max_health ~= 30 then error("max_health") end
            if worker.morphs[1].into ~= "town_hall" then error("morph into") end
            if worker.morphs[1].price[1].amount ~= 400 then error("morph cost") end
            if worker.morphs[1].time ~= 200 then error("morph time") end
            local soldier = content.entities.soldier
            if soldier.morphs ~= nil then error("soldier morphs") end
            if soldier.attack.damage ~= 10 then error("attack damage") end
            if soldier.attack.attack_range ~= 1 then error("attack range") end
            if content.resources[1] ~= "gold" then error("resources") end
            local gold = view.resources.gold
            return { { kind = "move", x = gold + worker.price[1].amount, y = hall.footprint.x } }
        end"#,
    );
    let mut runtime = load_ai(&source, &demo_like_content()).expect("load ai");

    let commands = runtime.think(&populated_view(0)).expect("think");

    assert_eq!(
        commands,
        // The cell (120 gold + 50 price, the hall's 8): its middle.
        vec![PlayerCommand::Move {
            target: utils::point("170.5", "8.5"),
            flush: true,
        }]
    );
}

#[test]
fn scripts_read_bodies_on_ground() {
    let source = ai_script(
        r#"function(state, view)
            local body = view.remains[1]
            if body == nil then error("no remains") end
            if body.type_name ~= "soldier" then error("type_name") end
            return { { kind = "move", x = body.x, y = body.y } }
        end"#,
    );
    let mut runtime = load_ai(&source, &demo_like_content()).expect("load ai");

    let commands = runtime.think(&populated_view(0)).expect("think");

    assert_eq!(
        commands,
        vec![PlayerCommand::Move {
            target: utils::point("6.5", "7.5"),
            flush: true,
        }]
    );
}

#[test]
fn content_view_reads_change_time_from_stat_at_base_rounded_up() {
    let source = r#"
        local GROUND = define_layer("ground", { level = 1 })
        local LAND = define_terrain("land")
        define_domain("ground", { layer = GROUND, terrains = "any" })
        define_entity_stat("change_time", 1)
        define_entity("walker", {
            location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
            movement = { precedence = 0, jostles = { "own", "ally", "neutral" } },
            stats = { weight = 1, speed = 1, turn_rate = 30, pivot_rate = 30, change_time = "2.5" },
            morphs = { { into = "flier", time = { stat = "change_time" }, placement = "reserve", cancel = "committed" } },
        })
        define_entity("flier", {
            location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
            movement = { precedence = 0, jostles = { "own", "ally", "neutral" } },
            stats = { weight = 1, speed = 1, turn_rate = 30, pivot_rate = 30 },
        })
    "#;
    let registry = content::load(&LuaEngine, source).expect("content loads");
    let view = ContentView::from_registry(&registry, MovementModel::Cell);
    let walker = view
        .entities
        .iter()
        .find(|entity| entity.name == "walker")
        .expect("the walker is in the view");

    // ⌈2.5⌉ = 3 ticks, as the change waits.
    assert_eq!(
        walker.morphs.as_ref().expect("the walker changes")[0].time,
        3
    );
}

#[test]
fn content_view_reports_extent_of_map_played() {
    // A walker declaring one cell with a circle of 0.9: one cell on a cell
    // map, ⌈1.8⌉ = 2 a side on a continuous one.
    let source = r#"
        local GROUND = define_layer("ground", { level = 1 })
        local LAND = define_terrain("land")
        define_domain("ground", { layer = GROUND, terrains = "any" })
        define_entity("walker", {
            location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.9" } } },
            movement = { precedence = 0, jostles = { "own", "ally", "neutral" } },
            stats = { weight = 1, speed = 1, turn_rate = 30, pivot_rate = 30 },
        })
    "#;
    let registry = content::load(&LuaEngine, source).expect("content loads");
    let size = |model| {
        ContentView::from_registry(&registry, model)
            .entities
            .iter()
            .find(|entity| entity.name == "walker")
            .expect("the walker is in the view")
            .size
    };

    assert_eq!(size(MovementModel::Cell), (1, 1));
    assert_eq!(size(MovementModel::Continuous), (2, 2));
}

#[test]
#[should_panic(
    expected = "entity type 'runner' moves but declares a cells outline, which the continuous movement model refuses"
)]
fn content_view_of_continuous_map_refuses_mover_declaring_cells_outline() {
    let source = r#"
        local GROUND = define_layer("ground", { level = 1 })
        local LAND = define_terrain("land")
        define_domain("ground", { layer = GROUND, terrains = "any" })
        define_entity("runner", {
            location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = "cells" } },
            movement = { precedence = 0, jostles = { "own", "ally", "neutral" } },
            stats = { weight = 1, speed = 1, turn_rate = 30, pivot_rate = 30 },
        })
    "#;
    let registry = content::load(&LuaEngine, source).expect("content loads");
    ContentView::from_registry(&registry, MovementModel::Continuous);
}

//
// ─── Helpers ─────────────────────────────────────────────────────────────────
//

/// Loads a brain through the engine the suite runs against — the only line
/// naming a binding.
fn load_ai(source: &str, content: &ContentView) -> ferrets_script::Result<Box<dyn AiRuntime>> {
    LuaEngine.load_ai(source, content)
}

/// A loadable one-brain script wrapping `think` (a Lua `function(state, view) …
/// end` literal) with a fixed name, period, and filtered vision, so a test
/// states only the behaviour it exercises. Tests that pin a specific period,
/// name, or vision spell out their own `define_ai`.
fn ai_script(think: &str) -> String {
    format!(
        r#"define_ai("test", {{ period = 1, vision = "filtered", detection = "detectors", think = {think} }})"#
    )
}

/// A brain that moves by its own think count, exercising persistent state.
const COUNTER: &str = r#"
    define_ai("counter", {
        period = 1,
        vision = "filtered",
        detection = "detectors",
        think = function(state, view)
            state.count = (state.count or 0) + 1
            return { { kind = "move", x = state.count, y = 0 } }
        end,
    })
"#;

/// A content view built from a real registry holding the `smithing` research
/// (30 gold, 200 ticks, requires "lab") and the free `tactics` unlock, plus
/// the handle `smithing` resolves to. The registry also carries four skills:
/// `battle_focus` (entity-cast on itself, requires `smithing`) and
/// `second_wind` (entity-cast transient on an ally), both carried by the `lab`
/// type; `rally_cry` (entity-cast on itself over ten ticks), carried by none;
/// and the player-cast `war_drums`.
fn research_content() -> (ContentView, ResearchId) {
    let mut registry = ContentRegistry::default();
    let ground = registry.register_layer("ground", LayerLevel::At(1), &[]);
    // A layer no requirement names, so the view lists only the named one.
    registry.register_layer("air", LayerLevel::At(5), &[]);
    let land = registry.register_terrain("land");
    registry.register_terrain("water");
    registry.register_domain("ground", DomainDef::new(ground, Terrains::Any, None));
    registry.register_resource("gold");
    let smithing = registry.register_research(
        "smithing",
        ResearchDef::new(
            price::from([("gold", 30)]),
            200,
            None,
            [Requirement::EntityType("lab".to_string())],
        ),
    );
    registry.register_research(
        "tactics",
        ResearchDef::new(Price::new(), 100, None, Vec::new()),
    );
    let battle_focus = registry.register_skill(
        "battle_focus",
        SkillDef {
            cooldown: 5,
            caster: SkillCaster::Entity {
                costs: Vec::new(),
                casting: Casting::Instant,
                effect: EntityCastEffect::Damage {
                    amount: FixedU64::ONE,
                    on: Recipient::Caster,
                },
            },
            requires: vec![Requirement::Research(smithing)],
        },
    );
    let second_wind = registry.register_skill(
        "second_wind",
        SkillDef {
            cooldown: 5,
            caster: SkillCaster::Entity {
                costs: Vec::new(),
                casting: Casting::Transient,
                effect: EntityCastEffect::Heal {
                    amount: FixedU64::ONE,
                    on: Recipient::Standing {
                        whom: Whom {
                            relations: Relations::FRIENDLY,
                            kinds: Kinds::Any,
                        },
                        reach: Reach::Wherever,
                    },
                },
            },
            requires: Vec::new(),
        },
    );
    registry.register_skill(
        "rally_cry",
        SkillDef {
            cooldown: 5,
            caster: SkillCaster::Entity {
                costs: Vec::new(),
                casting: Casting::Delayed {
                    point: Quantity::from(10),
                    period: Quantity::from(10),
                    pays: PaymentPoint::AtLanding,
                },
                effect: EntityCastEffect::Damage {
                    amount: FixedU64::ONE,
                    on: Recipient::Caster,
                },
            },
            requires: Vec::new(),
        },
    );
    let drums = registry.register_player_buff(
        "drums_haste",
        PlayerBuffDef {
            player_modifiers: Vec::new(),
            entity_modifiers: vec![EntityModifiers::Stats(vec![EntityModifier {
                stat: EntityStatId::SPEED,
                op: ModifierOp::PercentAdd,
                magnitude: FixedI64::ONE,
            }])],
            duration: Some(10),
            stack_rule: StackRule::Refresh,
        },
    );
    registry.register_skill(
        "war_drums",
        SkillDef {
            cooldown: 10,
            caster: SkillCaster::Player {
                price: Price::new(),
                effect: PlayerCastEffect::ApplyBuff(drums),
            },
            requires: Vec::new(),
        },
    );
    // The lab is the workshop the hub asks for by tag, so the tag has a
    // carrier and the hub can be unlocked.
    registry.register_tag("workshop");
    registry.register(
        EntityTypeDef::new("lab")
            .with_location(
                utils::GROUND_DOMAIN,
                CellSize::ONE,
                Solidity::Solid,
                Occupancy::Static,
                utils::GROUND,
            )
            .with_tags(["workshop"])
            .with_researcher([smithing])
            .with_pool(Pool::builtin(
                PoolId::ENERGY,
                FixedU64::from_num(50),
                FixedU64::ONE,
                FixedU64::ZERO,
                PoolInitial::Full,
            ))
            .with_skills([battle_focus, second_wind]),
    );
    // A primary offering one dock and the annex that stands in it, so a
    // requirement list may name an annex the registry will accept — and one
    // list naming all four named kinds, which is what a script reads them off.
    registry.register(
        EntityTypeDef::new("relay")
            .with_location(
                utils::GROUND_DOMAIN,
                CellSize::ONE,
                Solidity::Solid,
                Occupancy::Static,
                utils::GROUND,
            )
            .with_pool(Pool::health(10))
            .with_price([("gold", 10)])
            .with_rise(4, utils::rise_initial_pools(&[PoolId::HEALTH]))
            .with_annex(
                AloneConduct::Standing {
                    work: AnnexWork::Idles,
                    life: AnnexLife::Endures,
                },
                AnnexClaim::Bound,
            ),
    );
    registry.register(
        EntityTypeDef::new("hub")
            .with_location(
                utils::GROUND_DOMAIN,
                CellSize::ONE,
                Solidity::Solid,
                Occupancy::Static,
                utils::GROUND,
            )
            .with_pool(Pool::health(20))
            .with_stat(EntityStatId::BUILD_RANGE, FixedU64::ONE)
            .with_builder(
                ["relay"],
                BuilderAttendance::Crew(WorkPresence::Present {
                    crew: CrewLimit::ONE,
                }),
            )
            .with_docks([(CellPos::new(1, 0), Kinds::types(["relay"]))])
            .with_requires([
                Requirement::EntityType("lab".to_string()),
                Requirement::Tag("workshop".to_string()),
                Requirement::Research(smithing),
                Requirement::Annexed("relay".to_string()),
            ]),
    );
    registry.register(
        EntityTypeDef::new("outpost")
            .with_location(
                utils::GROUND_DOMAIN,
                CellSize::ONE,
                Solidity::Solid,
                Occupancy::Static,
                utils::GROUND,
            )
            .with_pool(Pool::health(20))
            .with_requires([Requirement::Any(vec![
                Requirement::EntityType("lab".to_string()),
                Requirement::All(vec![
                    Requirement::Health(Bound::Share(Threshold::Under(utils::fixed("0.5")))),
                    Requirement::Stat {
                        stat: EntityStatId::SPEED,
                        bound: Bound::Amount(Threshold::AtLeast(FixedU64::ONE)),
                    },
                    Requirement::Idle,
                    Requirement::IdleFor(40),
                    Requirement::UnhurtFor(200),
                    Requirement::Energy(Bound::Amount(Threshold::Under(FixedU64::from_num(20)))),
                    Requirement::Stat {
                        stat: EntityStatId::SPEED,
                        bound: Bound::Share(Threshold::AtLeast(utils::fixed("1.5"))),
                    },
                    Requirement::Risen,
                    Requirement::Unless(Box::new(Requirement::Idle)),
                    Requirement::Over {
                        terrains: Terrains::Only(land.into()),
                        coverage: Coverage::Any,
                        layers: ground.into(),
                    },
                    Requirement::Over {
                        terrains: Terrains::Any,
                        coverage: Coverage::Every,
                        layers: ground.into(),
                    },
                ]),
            ])]),
    );
    registry.validate();
    (
        ContentView::from_registry(&registry, MovementModel::Cell),
        smithing,
    )
}

fn empty_content() -> ContentView {
    ContentView {
        resources: Vec::new(),
        entities: Vec::new(),
        researches: Vec::new(),
        skills: Vec::new(),
    }
}

/// One worker type with the fields the reader script checks.
fn demo_like_content() -> ContentView {
    ContentView {
        resources: vec!["gold".to_string(), "wood".to_string()],
        entities: vec![
            EntityContentView {
                name: "peasant".to_string(),
                price: vec![("gold".to_string(), 50)],
                train_time: Some(40),
                rise_time: None,
                trains: None,
                builds: Some(vec!["town_hall".to_string()]),
                size: (1, 1),
                max_health: Some(30),
                attack: None,
                harvests: Some(vec!["gold".to_string()]),
                stores: None,
                can_move: true,
                researches: None,
                skills: None,
                requires: None,
                morphs: Some(vec![MorphView {
                    into: "town_hall".to_string(),
                    price: vec![("gold".to_string(), 400)],
                    time: 200,
                }]),
                breeder: None,
            },
            EntityContentView {
                name: "soldier".to_string(),
                price: vec![("gold".to_string(), 100)],
                train_time: Some(20),
                rise_time: None,
                trains: None,
                builds: None,
                size: (1, 1),
                max_health: Some(50),
                attack: Some(AttackView {
                    damage: 10,
                    attack_range: 1,
                }),
                harvests: None,
                stores: None,
                can_move: true,
                researches: None,
                skills: None,
                requires: None,
                morphs: None,
                breeder: None,
            },
        ],
        researches: Vec::new(),
        skills: Vec::new(),
    }
}

fn empty_view() -> GameView {
    view_at_tick(0)
}

fn view_at_tick(tick: u32) -> GameView {
    GameView {
        tick,
        player: 1,
        race: "human".to_string(),
        map_width: 64,
        map_height: 64,
        resources: Vec::new(),
        supply_provided: 0,
        supply_used: 0,
        researched: Vec::new(),
        researching: Vec::new(),
        my_entities: Vec::new(),
        ally_entities: Vec::new(),
        enemy_entities: Vec::new(),
        neutral_entities: Vec::new(),
        glimpses: Vec::new(),
        remains: Vec::new(),
    }
}

/// A view with a producing hall, two workers (one idle), and a gold mine.
fn populated_view(tick: u32) -> GameView {
    GameView {
        tick,
        player: 1,
        race: "human".to_string(),
        map_width: 64,
        map_height: 64,
        resources: vec![("gold".to_string(), 120), ("wood".to_string(), 40)],
        supply_provided: 0,
        supply_used: 0,
        researched: Vec::new(),
        researching: Vec::new(),
        my_entities: vec![
            EntityView {
                id: 1,
                type_name: "town_hall".to_string(),
                whereabouts: Whereabouts::Standing(CellRect::new(
                    CellPos::new(8, 9),
                    CellSize::new(3, 2),
                )),
                health: Some(800),
                energy: None,
                damage: None,
                armor: None,
                idle: false,
                concealed: false,
                buffs: Vec::new(),
                carrying: None,
                train_queue: vec!["peasant".to_string()],
                rising: false,
                disabled: false,
                stance: None,
                resource_amount: None,
                passengers: Vec::new(),
                broodlings: Vec::new(),
                bred_by: None,
                lifetime_left: None,
            },
            EntityView {
                id: 2,
                type_name: "peasant".to_string(),
                whereabouts: Whereabouts::Inside(1),
                health: Some(30),
                energy: None,
                damage: None,
                armor: None,
                idle: true,
                concealed: true,
                buffs: vec!["shadowmeld".to_string(), "on_fire".to_string()],
                carrying: Some(("gold".to_string(), 3)),
                train_queue: Vec::new(),
                rising: false,
                disabled: false,
                stance: Some("flee".to_string()),
                resource_amount: None,
                passengers: Vec::new(),
                broodlings: Vec::new(),
                bred_by: None,
                lifetime_left: None,
            },
        ],
        ally_entities: vec![EntityView {
            id: 5,
            type_name: "peasant".to_string(),
            whereabouts: Whereabouts::Untracked(CellRect::new(
                CellPos::new(20, 21),
                CellSize::new(1, 1),
            )),
            health: Some(30),
            energy: None,
            damage: None,
            armor: None,
            idle: true,
            concealed: false,
            buffs: Vec::new(),
            carrying: None,
            train_queue: Vec::new(),
            rising: false,
            disabled: false,
            stance: None,
            resource_amount: None,
            passengers: Vec::new(),
            broodlings: Vec::new(),
            bred_by: None,
            lifetime_left: None,
        }],
        enemy_entities: Vec::new(),
        neutral_entities: vec![EntityView {
            id: 3,
            type_name: "gold_mine".to_string(),
            whereabouts: Whereabouts::Standing(CellRect::new(
                CellPos::new(4, 4),
                CellSize::new(2, 2),
            )),
            health: None,
            energy: None,
            damage: None,
            armor: None,
            idle: true,
            concealed: false,
            buffs: Vec::new(),
            carrying: None,
            train_queue: Vec::new(),
            rising: false,
            disabled: false,
            stance: None,
            resource_amount: Some(900),
            passengers: Vec::new(),
            broodlings: Vec::new(),
            bred_by: None,
            lifetime_left: None,
        }],
        glimpses: vec![CellRect::new(CellPos::new(12, 9), CellSize::new(2, 2))],
        remains: vec![RemainsView {
            id: 4,
            type_name: "soldier".to_string(),
            x: 6,
            y: 7,
        }],
    }
}

/// Loads a one-expression think body and returns its first think error.
fn think_error(body: &str) -> ScriptError {
    let source = format!(
        r#"
        define_ai("failing", {{
            period = 1,
            vision = "filtered",
            detection = "detectors",
            think = function(state, view)
                {body}
            end,
        }})
        "#
    );
    let mut runtime = load_ai(&source, &empty_content()).expect("load ai");
    runtime.think(&empty_view()).expect_err("must reject")
}
