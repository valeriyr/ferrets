//! Supply cap: providers grant headroom, queued units reserve it, and the
//! production gate holds when it runs out.

mod utils;

use ferrets_content::{entity_stats::EntityStatId, player_stats::PlayerStatId, stats::ModifierOp};
use ferrets_math::FixedU64;
use ferrets_simulation::{
    command::PlayerCommand,
    player_stats::PlayerStats,
    supply::{self, DisplayedSupply},
};

//
// ─── Ceiling and exemptions ─────────────────────────────────────────────────
//

#[test]
fn max_supply_caps_provided() {
    let mut app = utils::supply_app();
    utils::create_owned(&mut app, "camp", 10, 10, 0);
    assert_eq!(supply::provided(app.world(), 0), FixedU64::from_num(8));

    app.world_mut().resource_mut::<PlayerStats>().set_base(
        0,
        PlayerStatId::MAX_SUPPLY,
        FixedU64::from_num(3),
    );

    assert_eq!(supply::provided(app.world(), 0), FixedU64::from_num(3));
}

#[test]
fn displayed_supply_rounds_used_up_and_provided_down() {
    let mut app = utils::supply_app();
    let lighter = utils::register_entity_buff(
        &mut app,
        "lighter",
        EntityStatId::SUPPLY_COST,
        ModifierOp::FlatAdd,
        "-0.5",
        None,
    );
    utils::create_owned(&mut app, "camp", 10, 10, 0);
    let (settler, _) = utils::create_owned(&mut app, "settler", 5, 5, 0);
    utils::apply_buff(app.world_mut(), settler, lighter);
    app.world_mut().resource_mut::<PlayerStats>().set_base(
        0,
        PlayerStatId::MAX_SUPPLY,
        utils::fixed("7.5"),
    );
    utils::run_ticks(&mut app, 1);

    // Used 1 − 0.5 = 0.5, read as 1; provided min(8, 7.5) = 7.5, read as 7.
    assert_eq!(
        supply::displayed(app.world(), 0),
        DisplayedSupply {
            used: 1,
            provided: 7,
        }
    );
}

#[test]
fn zero_cost_type_trains_over_cap() {
    let mut app = utils::supply_app();
    let (_, lodge_id) = utils::create_owned(&mut app, "lodge", 10, 10, 0);
    // A settler placed directly puts the player over its (empty) supply.
    utils::create_owned(&mut app, "settler", 5, 5, 0);
    utils::grant_gold(&mut app, 50);
    assert_eq!(supply::provided(app.world(), 0), FixedU64::ZERO);
    assert_eq!(supply::used(app.world(), 0), FixedU64::ONE);

    // A costless worker is admitted even over the cap...
    utils::push_command(
        &mut app,
        PlayerCommand::TrainEntity {
            trainer: lodge_id,
            type_name: "worker".into(),
        },
    );
    utils::run_ticks(&mut app, 10);
    assert_eq!(utils::count_of_type(app.world_mut(), "worker"), 1);
    assert_eq!(utils::gold(app.world()), 40);

    // ...while a costed settler from the same trainer stays refused.
    utils::train_settler(&mut app, lodge_id);
    utils::run_ticks(&mut app, 20);
    assert_eq!(utils::count_of_type(app.world_mut(), "settler"), 1);
    assert_eq!(utils::gold(app.world()), 40);
}
