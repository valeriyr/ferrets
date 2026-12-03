//! The demo's live map: a skirmish opens its map under the live map's rules.

use ferrets_bevy::{
    geometry::projection::Projection,
    simulation::{
        map::Map,
        movement_model::MovementModel,
        session::{
            GameSession, ai_hosting::AiHosting, authority::Authority, drop_policy::DropPolicy,
            finish_policy::FinishPolicy, local_role::LocalRole,
        },
    },
};
use ferrets_demo::map;
use ferrets_demo_content::{maps::skirmish, ruleset};

#[test]
fn opened_skirmish_map_follows_live_map_rules() {
    let registry = ferrets_demo_content::load().expect("demo content");
    let live = Map::from_data(
        &skirmish::data(Projection::Orthogonal, MovementModel::Continuous),
        &registry,
    );
    let session = GameSession::configured(
        LocalRole::Observer,
        Vec::new(),
        skirmish::NAME,
        Authority::Host {
            ai_hosting: AiHosting::Replicated,
        },
        DropPolicy::Automatic,
        FinishPolicy::Endless,
        ruleset::demo(),
    );

    let data = map::opened(&session, None, &live).expect("the session names a known map");

    assert_eq!(data.name(), skirmish::NAME);
    assert_eq!(data.projection(), Projection::Orthogonal);
    assert_eq!(data.movement_model(), MovementModel::Continuous);
}
