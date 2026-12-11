//! The per-entity pool store: its readings, its writes and a tick's flow.

use bevy_ecs::{change_detection::Mut, entity::Entity, world::World};
use ferrets_content::{
    pool::{Pool, PoolInitial},
    pool_def::PoolId,
    registry::ContentRegistry,
};
use ferrets_math::FixedU64;
use ferrets_simulation::components::pools::{self, PoolsComponent, Spending};

mod utils;

//
// ─── Store ────────────────────────────────────────────────────────────────────
//

#[test]
fn emptied_needs_pool_held_at_zero() {
    // 1 − 0.5 left is not emptied; 1 − 1 = 0 is; a pool the unit lacks is not.
    let (mut world, unit) = unit_with([Pool::health(1)]);
    pools::drain(&mut world, unit, PoolId::HEALTH, utils::fixed("0.5"));
    assert!(!store_of(&world, unit).emptied(PoolId::HEALTH));
    pools::drain(&mut world, unit, PoolId::HEALTH, utils::fixed("0.5"));
    assert!(store_of(&world, unit).emptied(PoolId::HEALTH));
    assert!(!store_of(&world, unit).emptied(PoolId::ENERGY));
}

#[test]
fn store_is_empty_only_without_any_pool() {
    assert!(PoolsComponent::default().is_empty());
    let (mut world, unit) = unit_with([Pool::health(1)]);
    pools::drain(&mut world, unit, PoolId::HEALTH, FixedU64::from_num(1));
    assert!(
        !store_of(&world, unit).is_empty(),
        "an emptied pool is still a pool"
    );
}

//
// ─── Displayed points ─────────────────────────────────────────────────────────
//

#[test]
fn full_health_displays_maximum() {
    assert_eq!(pools::displayed_health(FixedU64::from_num(50)), 50);
}

#[test]
fn sub_point_damage_stays_visible() {
    // 50 − 0.5 = 49.5: a fraction of a point lost still reads as lost (floor),
    // never rounded back up to full.
    assert_eq!(pools::displayed_health(utils::fixed("49.5")), 49);
}

#[test]
fn barely_alive_health_never_displays_zero() {
    // 0.5 is below a whole point but still alive, so it reads as 1, not 0.
    assert_eq!(pools::displayed_health(utils::fixed("0.5")), 1);
}

#[test]
fn emptied_health_displays_zero() {
    assert_eq!(pools::displayed_health(FixedU64::ZERO), 0);
}

#[test]
fn energy_displays_whole_points_held() {
    // 20.75 shows 20, and 0.5 shows 0: a fraction short of a point is not one.
    assert_eq!(pools::displayed_energy(utils::fixed("20.75")), 20);
    assert_eq!(pools::displayed_energy(utils::fixed("0.5")), 0);
}

//
// ─── Writes ───────────────────────────────────────────────────────────────────
//

#[test]
fn spawned_pool_starts_at_its_maximum() {
    let (world, unit) = unit_with([Pool::energy(40)]);
    assert_eq!(current_as_u32(&world, unit, PoolId::ENERGY), 40);
}

#[test]
fn reseed_starts_drained_pool_again_at_its_initial() {
    // 40 − 25 = 15, started again at the full 40.
    let (mut world, unit) = unit_with([Pool::energy(40)]);
    pools::drain(&mut world, unit, PoolId::ENERGY, FixedU64::from_num(25));
    pools::reseed(&mut world, unit, PoolId::ENERGY, PoolInitial::Full);
    assert_eq!(current_as_u32(&world, unit, PoolId::ENERGY), 40);
}

#[test]
#[should_panic(expected = "a pool inserted is one the entity lacks: PoolId(1)")]
fn seeding_pool_entity_has_panics() {
    let (mut world, unit) = unit_with([Pool::energy(40)]);
    pools::seed(&mut world, unit, PoolId::ENERGY, PoolInitial::Full);
}

#[test]
#[should_panic(expected = "a pool inserted is one the entity lacks: PoolId(0)")]
fn seeding_rising_pool_entity_has_panics() {
    let (mut world, unit) = unit_with([Pool::health(100)]);
    pools::seed_following_work(&mut world, unit, PoolId::HEALTH, PoolInitial::Full);
}

#[test]
#[should_panic(expected = "follow_maximum is given a pool following work: PoolId(0)")]
fn following_maximum_again_panics() {
    let (mut world, unit) = unit_with([Pool::health(100)]);
    pools::follow_maximum(&mut world, unit, PoolId::HEALTH);
}

#[test]
#[should_panic(expected = "reseed_following_work is given a pool following work: PoolId(0)")]
fn reseeding_rising_pool_following_maximum_panics() {
    let (mut world, unit) = unit_with([Pool::health(100)]);
    pools::reseed_following_work(&mut world, unit, PoolId::HEALTH, PoolInitial::Full);
}

#[test]
#[should_panic(expected = "step_with_work is given a pool following work: PoolId(0)")]
fn stepping_pool_following_maximum_with_work_panics() {
    let (mut world, unit) = unit_with([Pool::health(100)]);
    world.resource_scope(|world, registry: Mut<ContentRegistry>| {
        pools::step_with_work(
            world,
            &registry,
            unit,
            PoolId::HEALTH,
            FixedU64::from_num(50),
            FixedU64::from_num(50),
        );
    });
}

#[test]
#[should_panic(expected = "a pool holds no more than its maximum: PoolId(0) 101 > 100")]
fn stepping_with_work_past_maximum_panics() {
    let (mut world, unit) = unit_with([Pool::health(100)]);
    pools::remove(&mut world, unit, PoolId::HEALTH);
    pools::seed_following_work(
        &mut world,
        unit,
        PoolId::HEALTH,
        PoolInitial::Share(utils::fixed("0.25")),
    );
    world.resource_scope(|world, registry: Mut<ContentRegistry>| {
        pools::step_with_work(
            world,
            &registry,
            unit,
            PoolId::HEALTH,
            FixedU64::from_num(101),
            FixedU64::from_num(101),
        );
    });
}

#[test]
#[should_panic(expected = "reseed is given a pool following its maximum: PoolId(1)")]
fn reseeding_pool_entity_lacks_panics() {
    let (mut world, unit) = unit_with([Pool::health(50)]);
    pools::reseed(&mut world, unit, PoolId::ENERGY, PoolInitial::Full);
}

#[test]
fn drain_stops_at_empty() {
    // 30 − 45 is held at 0.
    let (mut world, unit) = unit_with([Pool::health(30)]);
    pools::drain(&mut world, unit, PoolId::HEALTH, FixedU64::from_num(45));
    assert_eq!(current_as_u32(&world, unit, PoolId::HEALTH), 0);
}

#[test]
#[should_panic(expected = "a pool changed is one the entity has")]
fn draining_pool_entity_lacks_panics() {
    let (mut world, unit) = unit_with([Pool::health(50)]);
    pools::drain(&mut world, unit, PoolId::ENERGY, FixedU64::from_num(1));
}

#[test]
fn spend_takes_only_what_pool_holds() {
    // 30 covers 20, leaving 10; 10 does not cover 20, and stays.
    let (mut world, unit) = unit_with([Pool::energy(30)]);
    assert_eq!(
        pools::spend(&mut world, unit, PoolId::ENERGY, FixedU64::from_num(20)),
        Spending::Paid
    );
    assert_eq!(
        pools::spend(&mut world, unit, PoolId::ENERGY, FixedU64::from_num(20)),
        Spending::Short
    );
    assert_eq!(current_as_u32(&world, unit, PoolId::ENERGY), 10);
}

#[test]
fn removed_pool_is_gone_and_others_stay() {
    let (mut world, unit) = unit_with([Pool::health(50), Pool::energy(20)]);
    pools::remove(&mut world, unit, PoolId::HEALTH);
    assert!(!store_of(&world, unit).has(PoolId::HEALTH));
    assert_eq!(current_as_u32(&world, unit, PoolId::ENERGY), 20);
}

#[test]
#[should_panic(expected = "a pool changed is one the entity has")]
fn restoring_pool_entity_lacks_panics() {
    let (mut world, unit) = unit_with([Pool::health(50)]);
    pools::restore(&mut world, unit, PoolId::ENERGY, FixedU64::from_num(5));
}

#[test]
#[should_panic(expected = "a pool holds no more than its maximum")]
fn following_past_maximum_panics() {
    let (mut world, unit) = unit_with([Pool::health(100)]);
    world.resource_scope(|world, registry: Mut<ContentRegistry>| {
        pools::follow_pool(
            world,
            &registry,
            unit,
            PoolId::HEALTH,
            FixedU64::from_num(101),
        );
    });
}

//
// ─── Flow ─────────────────────────────────────────────────────────────────────
//

#[test]
fn flow_drains_each_tick_and_stops_at_empty() {
    // 20 draining 3 a tick: 17, 14, 11, 8, 5, 2, then 2 − 3 is held at empty,
    // and stays there.
    let (mut world, unit) = unit_with([Pool::energy(20)]);
    for expected in [17, 14, 11, 8, 5, 2, 0, 0] {
        let held = pools::flow(
            &mut world,
            unit,
            PoolId::ENERGY,
            FixedU64::from_num(20),
            FixedU64::ZERO,
            FixedU64::from_num(3),
        );
        assert_eq!(held, FixedU64::from_num(expected));
    }
}

#[test]
fn flow_moves_by_regeneration_net_of_drain() {
    // Each tick moves by 1 − 3 = −2: 20 → 18 → 16 → 14.
    let (mut world, unit) = unit_with([Pool::energy(20)]);
    for expected in [18, 16, 14] {
        let held = pools::flow(
            &mut world,
            unit,
            PoolId::ENERGY,
            FixedU64::from_num(20),
            FixedU64::from_num(1),
            FixedU64::from_num(3),
        );
        assert_eq!(held, FixedU64::from_num(expected));
    }
}

#[test]
fn balanced_flow_holds_full_pool() {
    // 3 − 3 = 0: the full 20 stays 20.
    let (mut world, unit) = unit_with([Pool::energy(20)]);
    let held = pools::flow(
        &mut world,
        unit,
        PoolId::ENERGY,
        FixedU64::from_num(20),
        FixedU64::from_num(3),
        FixedU64::from_num(3),
    );
    assert_eq!(held, FixedU64::from_num(20));
}

#[test]
fn flow_settles_under_lowered_maximum() {
    // A full 40 under a maximum lowered to 15 settles at 15, its regeneration
    // held under it.
    let (mut world, unit) = unit_with([Pool::health(40)]);
    let held = pools::flow(
        &mut world,
        unit,
        PoolId::HEALTH,
        FixedU64::from_num(15),
        FixedU64::lit("0.5"),
        FixedU64::ZERO,
    );
    assert_eq!(held, FixedU64::from_num(15));
}

#[test]
fn flow_under_lowest_maximum_keeps_pool_from_empty() {
    // The lowest a health maximum folds to is 1: a full pool under it holds
    // 1, not empty.
    let (mut world, unit) = unit_with([Pool::health(40)]);
    let held = pools::flow(
        &mut world,
        unit,
        PoolId::HEALTH,
        FixedU64::ONE,
        FixedU64::ZERO,
        FixedU64::ZERO,
    );
    assert_eq!(held, FixedU64::ONE);
}

//
// ─── Helpers ──────────────────────────────────────────────────────────────────
//

/// A world with one spawned unit carrying `pools`, each full.
fn unit_with(pools: impl IntoIterator<Item = Pool>) -> (World, Entity) {
    let mut world = utils::world(pools);
    let unit = utils::spawn_unit(&mut world, 5, 5);
    (world, unit)
}

/// The pool store `entity` carries.
fn store_of(world: &World, entity: Entity) -> &PoolsComponent {
    world
        .get::<PoolsComponent>(entity)
        .expect("a simulation entity carries a pool store")
}

/// What `entity`'s `pool` holds, as a whole number. Panics when the entity
/// has no such pool or its value is not whole.
fn current_as_u32(world: &World, entity: Entity, pool: PoolId) -> u32 {
    let value = store_of(world, entity)
        .current(pool)
        .expect("the entity carries the pool");
    assert!(
        value.frac() == FixedU64::ZERO,
        "the entity's {pool:?} {value} is a whole number"
    );
    value.to_num::<u32>()
}
