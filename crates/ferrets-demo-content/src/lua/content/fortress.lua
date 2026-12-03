-- The lake boss: a raceless sea fortress spawning free ships. Ships are
-- ranged so they shell shore targets; the fortress is the boss's building.
define_entity("ship", {
    location = { domain = "naval", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.25", turn_rate = 6, pivot_rate = 9, weight = 6,
        damage = 12, attack_range = 5, acquire_range = 8, attack_period = 10, damage_point = 4,
        -- Sees past its acquire range so its circular vision covers the square it
        -- can auto-engage.
        sight_range = 12,
        supply_cost = 1,
    },
    pools = { health = { maximum = 80 } },
    dying = { time = 2 },
    -- Shore bombardment: a slow ball, so shots at a moving target are wasted.
    attack = { targets = GROUND | AIR, projectile = "cannonball" },
    train_time = 100,
})
-- The fortress is tall enough to be in the way of what flies: it is in
-- the ground layer over deep water and occupies the air over it too, so fliers
-- must go around a keep that ships must also go around. It is the only
-- thing on the map that closes the air, which is what gives the air layer
-- any shape at all. Occupying the air only blocks it; the keep declares
-- itself targetable from the air too, so anti-air may answer it, while it is
-- detected, as every body is, on the ground layer it stands on.
-- Four guns, one at each corner, which is what a building has instead of
-- turning: the keep stands square to the map wherever it was put and only
-- the guns come about — at sixty degrees a second, so bringing one onto
-- something behind it takes three seconds, and the corner already facing a
-- threat is the one that answers it. Their reach of twelve clears the lake
-- around it and reaches its shore, so approaching the boss by land is
-- answered rather than merely watched; it sees further still, since a gun
-- that acquires what it cannot see is a gun waiting for a target to walk
-- into it. Each fires through sixty degrees, thirty either side of where it
-- points, so a raid on one side is worked by the two guns that bear and
-- ignored by the two that do not. The shell is slow and aimed at a place
-- rather than a body, so one laboriously-aimed round is a round a moving
-- target can walk out from under.
define_turret("keep_gun", {
    targets = GROUND | AIR,
    projectile = "shell",
})
define_entity("sea_fortress", {
    location = { domain = "deep_naval", size = { 5, 5 }, solidity = "solid", occupies = GROUND | AIR, occupancy = "static" },
    targetable = GROUND | AIR,
    stats = { sight_range = 16, supply_provided = 5,
        damage = 10, attack_range = 12, acquire_range = 14, attack_period = 30,
        damage_point = 12, aim_rate = 3, attack_arc = 60,
    },
    pools = { health = { maximum = 1500 } },
    dying = { time = 2 },
    -- One gun at each corner, all reading the same numbers: four times the
    -- fire of the old single mount, so each round is a quarter of what that
    -- one carried. They spread their own targets, which is what four guns on
    -- one keep are for — a raid of four is answered four times over rather
    -- than one of them shot at four times.
    turrets = {
        { turret = "keep_gun", at = { 0, 0 }, size = { 2, 2 } },
        { turret = "keep_gun", at = { 3, 0 }, size = { 2, 2 } },
        { turret = "keep_gun", at = { 0, 3 }, size = { 2, 2 } },
        { turret = "keep_gun", at = { 3, 3 }, size = { 2, 2 } },
    },
    turret_fire = "spread",
    trainer = { trains = { "ship" } },
    tags = { "building" },
})
