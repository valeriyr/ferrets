//! Content validation: every invalid [`EntityTypeDef`] must panic at
//! construction, not misbehave at runtime.

mod utils;

use ferrets_content::{
    berths::{BerthGroup, BerthsDef},
    brood::{BreederDef, OrphanFate},
    build::BuilderAttendance,
    dying::{Bequest, DeathKind, DyingDef, LeftBy},
    entity_stats::EntityStatId,
    entity_type_def::EntityTypeDef,
    kinds::Kinds,
    landing::Landing,
    location::{Occupancy, Outline, Solidity},
    pool::Pool,
    pool_def::PoolId,
    quantity::Quantity,
    resource::{Banking, DepletionPolicy, HarvestData},
    rise::RisePool,
    work::{Attachment, BerthStance, CrewLimit, WorkPresence},
};
use ferrets_geometry::cell_size::CellSize;
use ferrets_math::{FixedU64, fixed_vec2::FixedVec2};
use ferrets_nav_grid::layer_mask::LayerMask;

//
// ─── Happy path ───────────────────────────────────────────────────────────────
//

#[test]
fn fully_loaded_definition_is_valid() {
    let def = utils::walking("factotum", utils::GROUND_DOMAIN)
        .with_movement(
            utils::movement(),
            utils::fixed("0.5"),
            FixedU64::ONE,
            FixedU64::from_num(360),
            FixedU64::from_num(360),
        )
        .with_pool(Pool::health(50))
        .with_dying(3, [])
        .with_attack(utils::weapon(utils::GROUND), 10, 1, 1, 4, 2)
        .with_price([("gold", 30), ("wood", 10)])
        .with_train_time(4)
        .with_rise(6, utils::rise_initial_pools(&[PoolId::HEALTH]))
        .with_trainer(["footman"])
        .with_warper(["footman"], Vec::new(), Landing::Sighted)
        .with_stat(EntityStatId::BUILD_RANGE, FixedU64::ONE)
        .with_builder(
            ["depot"],
            BuilderAttendance::Crew(WorkPresence::Hidden {
                crew: CrewLimit::ONE,
            }),
        )
        .with_resource_source("gold", DepletionPolicy::Destroy)
        .with_resource_carrier([(
            "gold",
            HarvestData::new(
                5,
                5,
                2,
                WorkPresence::Hidden {
                    crew: CrewLimit::ONE,
                },
                Banking::Carried,
                Kinds::Any,
            ),
        )])
        .with_resource_storage(["gold"]);

    assert_eq!(def.name, "factotum");
}

//
// ─── Pools ────────────────────────────────────────────────────────────────────
//

#[test]
fn pools_are_kept_in_pool_order_whatever_order_they_are_given() {
    let def = utils::standing("well", utils::GROUND_DOMAIN)
        .with_pool(Pool::energy(40))
        .with_pool(Pool::health(100));

    let ids: Vec<PoolId> = def.base_stats.pools().map(|pool| pool.id()).collect();
    assert_eq!(ids, vec![PoolId::HEALTH, PoolId::ENERGY]);
}

#[test]
fn pool_given_twice_keeps_later_declaration() {
    let def = utils::standing("well", utils::GROUND_DOMAIN)
        .with_pool(Pool::health(20))
        .with_pool(Pool::health(30));

    assert_eq!(def.base_stats.pools().count(), 1);
    assert_eq!(
        def.base_stats
            .pool(PoolId::HEALTH)
            .map(|pool| pool.maximum()),
        Some(FixedU64::from_num(30))
    );
}

#[test]
#[should_panic(expected = "is filled by a declared pool")]
fn stat_set_beside_its_pool_panics() {
    let _ = utils::standing("well", utils::GROUND_DOMAIN)
        .with_pool(Pool::energy(20))
        .with_stat(EntityStatId::ENERGY_REGEN, FixedU64::from_num(1));
}

#[test]
#[should_panic(expected = "is set on its own and filled by")]
fn pool_declared_over_own_stat_panics() {
    let _ = utils::standing("well", utils::GROUND_DOMAIN)
        .with_stat(EntityStatId::ENERGY_REGEN, FixedU64::from_num(1))
        .with_pool(Pool::energy(20));
}

//
// ─── Identity and footprint ───────────────────────────────────────────────────
//

#[test]
#[should_panic(expected = "name must not be empty")]
fn empty_name_panics() {
    EntityTypeDef::new("");
}

#[test]
#[should_panic(expected = "occupies must not be empty")]
fn empty_occupies_panics() {
    EntityTypeDef::new("footman").with_location(
        utils::GROUND_DOMAIN,
        CellSize::ONE,
        Solidity::Solid,
        Occupancy::Static,
        LayerMask::EMPTY,
    );
}

#[test]
#[should_panic(expected = "size dimensions must be greater than 0")]
fn zero_footprint_panics() {
    EntityTypeDef::new("footman").with_location(
        utils::GROUND_DOMAIN,
        CellSize::new(0, 2),
        Solidity::Solid,
        Occupancy::Static,
        utils::GROUND,
    );
}

#[test]
#[should_panic(expected = "radius must be greater than 0")]
fn zero_radius_panics() {
    EntityTypeDef::new("footman").with_location(
        utils::GROUND_DOMAIN,
        CellSize::ONE,
        Solidity::Solid,
        Occupancy::Claim(Outline::Circle {
            radius: FixedU64::ZERO,
        }),
        utils::GROUND,
    );
}

#[test]
fn radius_at_bound_is_accepted() {
    let def = EntityTypeDef::new("footman").with_location(
        utils::GROUND_DOMAIN,
        CellSize::ONE,
        Solidity::Solid,
        Occupancy::Claim(Outline::Circle {
            radius: FixedU64::from_num(1024),
        }),
        utils::GROUND,
    );

    assert_eq!(
        def.location.as_ref().and_then(|location| location.radius()),
        Some(FixedU64::from_num(1024))
    );
}

#[test]
#[should_panic(expected = "radius must be at most 1024")]
fn radius_above_bound_panics() {
    EntityTypeDef::new("footman").with_location(
        utils::GROUND_DOMAIN,
        CellSize::ONE,
        Solidity::Solid,
        Occupancy::Claim(Outline::Circle {
            radius: FixedU64::from_num(1025),
        }),
        utils::GROUND,
    );
}

//
// ─── Dying phase ──────────────────────────────────────────────────────────────
//
// Stat invariants (positive health/speed/attack_period/damage_point, weapon completeness)
// are validated at registration, not construction — see the registry tests.
//

#[test]
#[should_panic(expected = "a dying time of no ticks is no dying time at all")]
fn dying_time_of_no_ticks_panics() {
    // None is how a type says it waits not at all; a stated zero is a number
    // meaning the same thing twice.
    DyingDef::new(Some(0), Vec::new());
}

#[test]
#[should_panic(expected = "entity_type must not be empty")]
fn empty_bequest_type_panics() {
    Bequest::new("", 1, LeftBy::Ordinary);
}

#[test]
#[should_panic(expected = "leaves none of it")]
fn bequest_of_none_panics() {
    Bequest::new("corpse", 0, LeftBy::Ordinary);
}

#[test]
#[should_panic(expected = "is left by no death at all")]
fn bequest_no_death_hands_on_panics() {
    Bequest::new("corpse", 1, LeftBy::Named(Vec::new()));
}

#[test]
#[should_panic(expected = "a bequest of 'corpse' names Killed twice")]
fn bequest_naming_one_death_twice_panics() {
    Bequest::new(
        "corpse",
        1,
        LeftBy::Named(vec![DeathKind::Killed, DeathKind::Killed]),
    );
}

#[test]
#[should_panic(expected = "a death leaves 'corpse' twice")]
fn leaving_one_type_twice_panics() {
    DyingDef::new(
        Some(2),
        vec![
            Bequest::new("corpse", 1, LeftBy::Ordinary),
            Bequest::new("corpse", 2, LeftBy::Ordinary),
        ],
    );
}

#[test]
fn ordinary_bequest_is_left_by_death_that_ends_life() {
    let bequest = Bequest::new("corpse", 1, LeftBy::Ordinary);

    assert!(bequest.left_by(DeathKind::Killed));
    assert!(bequest.left_by(DeathKind::Expired));
    // Taken off the board rather than killed: the site it founded swallowed it.
    assert!(!bequest.left_by(DeathKind::Consumed));
    assert!(!bequest.left_by(DeathKind::Canceled));
}

#[test]
fn named_bequest_is_left_by_exactly_what_it_names() {
    let bequest = Bequest::new("corpse", 1, LeftBy::Named(vec![DeathKind::Canceled]));

    assert!(bequest.left_by(DeathKind::Canceled));
    assert!(!bequest.left_by(DeathKind::Killed));
}

//
// ─── Cost and production ──────────────────────────────────────────────────────
//

#[test]
#[should_panic(expected = "price resource kinds must not be empty")]
fn empty_price_kind_panics() {
    footman().with_price([("", 30)]);
}

#[test]
#[should_panic(expected = "price amounts must be greater than 0")]
fn zero_price_amount_panics() {
    footman().with_price([("gold", 0)]);
}

#[test]
#[should_panic(expected = "train_time must be greater than 0")]
fn zero_train_time_panics() {
    footman().with_train_time(0);
}

#[test]
#[should_panic(expected = "rise time must be greater than 0")]
fn zero_rise_time_panics() {
    footman().with_rise(0, utils::rise_initial_pools(&[PoolId::HEALTH]));
}

#[test]
#[should_panic(expected = "a rise names each pool once: PoolId(0)")]
fn rise_naming_pool_twice_panics() {
    footman().with_rise(
        4,
        utils::rise_initial_pools(&[PoolId::HEALTH, PoolId::HEALTH]),
    );
}

#[test]
#[should_panic(expected = "trains must not be empty")]
fn empty_trains_list_panics() {
    footman().with_trainer(Vec::<String>::new());
}

#[test]
#[should_panic(expected = "trained type names must not be empty")]
fn empty_trains_entry_panics() {
    footman().with_trainer(["footman", ""]);
}

#[test]
#[should_panic(expected = "warps must not be empty")]
fn empty_warps_list_panics() {
    footman().with_warper(Vec::<String>::new(), Vec::new(), Landing::Sighted);
}

#[test]
#[should_panic(expected = "warped type names must not be empty")]
fn empty_warps_entry_panics() {
    footman().with_warper(["footman", ""], Vec::new(), Landing::Sighted);
}

#[test]
#[should_panic(expected = "builds must not be empty")]
fn empty_builds_list_panics() {
    footman().with_builder(
        Vec::<String>::new(),
        BuilderAttendance::Crew(WorkPresence::Hidden {
            crew: CrewLimit::ONE,
        }),
    );
}

#[test]
#[should_panic(expected = "constructed type names must not be empty")]
fn empty_builds_entry_panics() {
    footman().with_builder(
        [""],
        BuilderAttendance::Crew(WorkPresence::Hidden {
            crew: CrewLimit::ONE,
        }),
    );
}

#[test]
fn type_that_trains_and_rises_is_produced_over_its_train_time() {
    let def = rising_blade().with_train_time(30);
    assert_eq!(def.production_time(), Some(30));
}

#[test]
fn type_that_only_rises_is_produced_over_its_rise_time() {
    assert_eq!(rising_blade().production_time(), Some(10));
}

//
// ─── Resources ────────────────────────────────────────────────────────────────
//

#[test]
#[should_panic(expected = "kind must not be empty")]
fn empty_source_kind_panics() {
    footman().with_resource_source("", DepletionPolicy::Destroy);
}

#[test]
#[should_panic(expected = "harvest_time must be greater than 0")]
fn zero_harvest_time_panics() {
    HarvestData::new(
        5,
        5,
        0,
        WorkPresence::Present {
            crew: CrewLimit::ONE,
        },
        Banking::Carried,
        Kinds::Any,
    );
}

#[test]
#[should_panic(expected = "capacity must be greater than 0")]
fn zero_carry_capacity_panics() {
    HarvestData::new(
        0,
        0,
        2,
        WorkPresence::Present {
            crew: CrewLimit::ONE,
        },
        Banking::Carried,
        Kinds::Any,
    );
}

#[test]
#[should_panic(expected = "carries must not be empty")]
fn empty_carries_list_panics() {
    footman().with_resource_carrier(Vec::<(String, HarvestData)>::new());
}

#[test]
#[should_panic(expected = "carried resource kinds must not be empty")]
fn empty_carry_kind_panics() {
    footman().with_resource_carrier([(
        "",
        HarvestData::new(
            5,
            5,
            2,
            WorkPresence::Present {
                crew: CrewLimit::ONE,
            },
            Banking::Carried,
            Kinds::Any,
        ),
    )]);
}

#[test]
#[should_panic(expected = "accepts must not be empty")]
fn empty_storage_accepts_panics() {
    footman().with_resource_storage(Vec::<String>::new());
}

#[test]
#[should_panic(expected = "accepted resource kinds must not be empty")]
fn empty_storage_kind_panics() {
    footman().with_resource_storage(["gold", ""]);
}

//
// ─── Berths ───────────────────────────────────────────────────────────────────
//

#[test]
#[should_panic(expected = "a berth group must have at least one point")]
fn berth_group_without_points_panics() {
    BerthGroup::new(Vec::<FixedVec2>::new(), 1);
}

#[test]
#[should_panic(expected = "a berth group must seat at least one worker")]
fn berth_group_without_slots_panics() {
    BerthGroup::new([middle()], 0);
}

#[test]
#[should_panic(expected = "a berth group cannot seat more workers than it has points")]
fn berth_group_seating_more_than_its_points_panics() {
    BerthGroup::new([middle()], 2);
}

#[test]
#[should_panic(expected = "berth groups must not be empty")]
fn berths_without_groups_panics() {
    BerthsDef::new(Vec::<(String, BerthGroup)>::new());
}

#[test]
#[should_panic(expected = "berth group names must not be empty")]
fn empty_berth_group_name_panics() {
    BerthsDef::new([("", BerthGroup::new([middle()], 1))]);
}

#[test]
#[should_panic(expected = "breeds must not be empty")]
fn breeder_of_nothing_panics() {
    BreederDef::new("", Quantity::from(10), 2, 0, OrphanFate::Perish);
}

#[test]
#[should_panic(expected = "a brood limit must admit at least one broodling")]
fn breeder_with_limit_of_zero_panics() {
    BreederDef::new("grub", Quantity::from(10), 0, 0, OrphanFate::Perish);
}

#[test]
#[should_panic(expected = "a brood cannot owe more broodlings than its limit admits")]
fn breeder_owing_more_than_its_limit_panics() {
    BreederDef::new("grub", Quantity::from(10), 2, 3, OrphanFate::Perish);
}

#[test]
#[should_panic(expected = "berths must not be empty")]
fn attachment_without_group_panics() {
    Attachment::new("", BerthStance::Still);
}

#[test]
#[should_panic(expected = "a berth-to-berth speed must be greater than 0")]
fn attachment_moving_at_no_speed_panics() {
    Attachment::new(
        "rim",
        BerthStance::Roaming {
            speed: FixedU64::ZERO,
            dwell: 4,
        },
    );
}

#[test]
#[should_panic(expected = "an orbit radius must be greater than 0")]
fn attachment_orbiting_at_no_distance_panics() {
    Attachment::new(
        "rim",
        BerthStance::Orbit {
            radius: FixedU64::ZERO,
            period: 4,
        },
    );
}

#[test]
#[should_panic(expected = "an orbit period must be greater than 0")]
fn attachment_orbiting_in_no_time_panics() {
    Attachment::new(
        "rim",
        BerthStance::Orbit {
            radius: FixedU64::ONE,
            period: 0,
        },
    );
}

//
// ─── Bonus damage ─────────────────────────────────────────────────────────────
//

#[test]
fn bonus_against_sums_type_and_tag_matches() {
    let def = footman().with_bonus_damage_vs([("keep", 10u32), ("building", 5u32)]);

    assert_eq!(def.bonus_against("keep", |tag| tag == "building"), 15);
}

#[test]
fn bonus_against_without_match_is_zero() {
    let def = footman().with_bonus_damage_vs([("building", 5u32)]);

    assert_eq!(def.bonus_against("footman", |_| false), 0);
}

#[test]
fn bonus_against_ignores_tags_absent_from_bonus_keys() {
    let def = footman().with_bonus_damage_vs([("building", 5u32)]);

    assert_eq!(def.bonus_against("footman", |tag| tag == "armored"), 0);
}

#[test]
#[should_panic(expected = "bonus_damage_vs keys must not be empty")]
fn empty_bonus_key_panics() {
    footman().with_bonus_damage_vs([("", 5u32)]);
}

//
// ─── Whole-number readings ────────────────────────────────────────────────────
//

#[test]
fn base_ticks_round_up() {
    // A lifetime of 2.25 ticks reads as 3; one the type lacks, as none.
    let def = footman().with_stat(EntityStatId::LIFETIME, utils::fixed("2.25"));
    assert_eq!(def.base_ticks(EntityStatId::LIFETIME), Some(3));
    assert_eq!(def.base_ticks(EntityStatId::LOAD_PERIOD), None);
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// The middle of a one-cell footprint, as a berth point.
fn middle() -> FixedVec2 {
    FixedVec2::new(utils::signed_fixed("0.5"), utils::signed_fixed("0.5"))
}

fn footman() -> EntityTypeDef {
    utils::standing("footman", utils::GROUND_DOMAIN)
}

/// A one-cell `blade` with 20 health that rises over ten ticks, its health
/// at its initial.
fn rising_blade() -> EntityTypeDef {
    EntityTypeDef::new("blade")
        .with_location(
            utils::GROUND_DOMAIN,
            CellSize::ONE,
            Solidity::Solid,
            Occupancy::Static,
            utils::GROUND,
        )
        .with_pool(Pool::health(20))
        .with_rise(10, [(PoolId::HEALTH, RisePool::Initial)])
}
