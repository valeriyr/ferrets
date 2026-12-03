-- Nothing of the elves' is carried home: a wisp hovers in a tree and draws
-- wood out of it without felling it, alone, or works the rim of a mine
-- the elves have entangled, spot by spot with its fellows, draining it —
-- and the take goes straight to the stockpile, so no elf building stores
-- anything. A wisp is spent on what it builds, like a drone. Every
-- structure but the moon well roots and uproots: rooted it trains or
-- shoots at range; uprooted it walks and bites, and trains nothing.
-- Nothing of the elves' takes root on creep or on blight, neither a
-- wisp's site nor a walker settling down: the ground another race has
-- made its own is ground no ancient will stand in.

-- The elves' buildings walk: all but the moon well uproot into a form that
-- fights and roots again where it stops.
define_race("elves")

define_entity("wisp", {
    race = "elves",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.3", turn_rate = 30, pivot_rate = 30, weight = 1, sight_range = 4,
        build_range = 1, harvest_range = 1,
        supply_cost = 1,
        cargo_size = 1,
    },
    pools = { health = { maximum = 30 } },
    dying = { time = 2 },
    price = { gold = 50 },
    train_time = 40,
    builder = {
        builds = { "tree_of_life", "moon_well", "ancient_of_war", "ancient_protector", "entangled_mine" },
        attendance = "consumed",
    },
    tags = { "biological" },
    -- Gold is drawn from the rim of an entangled mine: a wisp works a spot
    -- for two seconds, then drifts straight across to another free one of
    -- its own picking, so a crowd of them never moves as one.
    -- Wood is drawn from a tree's canopy, the wisp hovering in a slow
    -- circle inside the crown.
    resource_carrier = {
        gold = {
            capacity = 5, time = 20, banking = "direct",
            presence = { attached = { berths = "rim", stance = { roaming = { speed = "0.05", dwell = 40 } } } },
        },
        wood = {
            capacity = 5, time = 20, banking = "direct", drain = 0,
            presence = { attached = { berths = "canopy", stance = { orbit = { radius = "0.3", period = 60 } } } },
        },
    },
})

-- Raised over a gold mine, the entangled mine is the mine from then on:
-- it takes the gold that was left, seats five wisps round its rim, falls
-- when they drain it, and gives the mine back with what remains if it is
-- torn down or destroyed first. Only the elves that own it may work it.
-- A mine is where it is, so creep under it is no bar, unlike the ancients.
define_entity("entangled_mine", {
    race = "elves",
    location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 6 },
    pools = { health = { maximum = 600 } },
    dying = { time = 2 },
    price = { gold = 100 },
    rise = { time = 100, pools = { health = "initial" } },
    tags = { "building" },
    resource_source = { kind = "gold", depletion = "destroy" },
    overbuilds = "gold_mine",
    -- Twelve spots to drift between, five wisps at a time on them.
    berths = { rim = { points = rim(2, 2), slots = 5 } },
})

-- A rooted form and the walker it uproots into, as one pair: the same
-- footprint both ways, the walker wading shallow water where the rooted
-- form stands only on land, so it roots only off the water. Rooting
-- reserves that ground the moment it is ordered; uprooting checks
-- nothing, since the cells are already its own.
-- Both take two seconds, cost nothing, and can be called off. The walker
-- keeps the building tag and the headroom the rooted form gives, and
-- bites at what it reaches.
local function ancient(name, size, rooted, walker)
    local uprooted = name .. "_uprooted"
    define_entity(name, {
        race = "elves",
        location = { domain = "land", size = size, solidity = "solid", occupancy = "static" },
        stats = rooted.stats,
        pools = rooted.pools,
        dying = { time = 2 },
        price = rooted.price,
        rise = rooted.rise,
        trainer = rooted.trainer,
        attack = rooted.attack,
        tags = { "building" },
        field_placement = { NOT_ON_CREEP, NOT_ON_BLIGHT },
        field_sources = rooted.field_sources,
        morphs = {
            { into = uprooted, land_pool_carry = { health = "clamp" }, time = 40, placement = "revalidate", cancel = "refundable" },
        },
    })
    define_entity(uprooted, {
        race = "elves",
        location = { domain = "ground", size = size, solidity = "solid", occupancy = { claim = { radius = walker.radius } } },
        movement = MOVER,
        stats = walker.stats,
        pools = walker.pools,
        dying = { time = 2 },
        attack = { targets = GROUND },
        tags = { "building" },
        selection = { priority = 6 },
        morphs = {
            { into = name, land_pool_carry = { health = "clamp" }, time = 40, placement = "reserve", cancel = "refundable" },
        },
    })
end

-- The hall: trains wisps rooted; uprooted it lumbers and swats.
ancient("tree_of_life", { 3, 3 }, {
    stats = { sight_range = 9, supply_provided = 10 },
    pools = { health = { maximum = 800 } },
    price = { gold = 400 },
    rise = { time = 200, pools = { health = "initial" } },
    trainer = { trains = { "wisp" } },
}, {
    radius = "1.5",
    stats = {
        speed = "0.1", turn_rate = 6, pivot_rate = 6, pivot_angle = 90, weight = 12, sight_range = 9, supply_provided = 10,
        damage = 20, attack_range = 1, acquire_range = 5, attack_period = 30, damage_point = 10,
    },
    pools = { health = { maximum = 800 } },
})
-- The moon well feeds the army the way a farm does. It is the one elf
-- structure with no legs: a well stays where it was dug.
define_entity("moon_well", {
    race = "elves",
    location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 3, supply_provided = 6 },
    pools = { health = { maximum = 200 } },
    dying = { time = 2 },
    price = { gold = 40, wood = 20 },
    rise = { time = 60, pools = { health = "initial" } },
    tags = { "building" },
    field_placement = { NOT_ON_CREEP, NOT_ON_BLIGHT },
})
-- The war ancient: huntresses and nagas rooted, a heavy bite uprooted.
ancient("ancient_of_war", { 3, 3 }, {
    stats = { sight_range = 6 },
    pools = { health = { maximum = 500 } },
    price = { gold = 200, wood = 100 },
    rise = { time = 120, pools = { health = "initial" } },
    trainer = { trains = { "huntress", "naga" } },
}, {
    radius = "1.5",
    stats = {
        speed = "0.15", turn_rate = 8, pivot_rate = 8, pivot_angle = 90, weight = 10, sight_range = 6,
        damage = 25, attack_range = 1, acquire_range = 5, attack_period = 25, damage_point = 8,
    },
    pools = { health = { maximum = 500 } },
})
-- The tower: rooted it throws at range, over the ground layer and into the
-- air; uprooted it can only bite at what walks up to it.
-- Rooted, the protector also sees through cloaks: the elves' one detector.
ancient("ancient_protector", { 2, 2 }, {
    stats = { armor = 1, sight_range = 8,
        damage = 14, attack_range = 6, acquire_range = 7, attack_period = 20, damage_point = 5,
    },
    pools = { health = { maximum = 300 } },
    price = { gold = 120, wood = 40 },
    rise = { time = 80, pools = { health = "initial" } },
    attack = { targets = GROUND | AIR, projectile = "arrow" },
    field_sources = {
        { field = "true_sight", area = 7, growth = "instant", while_rising = "nothing", while_disabled = "nothing" },
    },
}, {
    radius = "1",
    stats = {
        speed = "0.15", turn_rate = 12, pivot_rate = 12, weight = 6, armor = 1, sight_range = 8,
        damage = 14, attack_range = 1, acquire_range = 5, attack_period = 20, damage_point = 5,
    },
    pools = { health = { maximum = 300 } },
})

-- The huntress lies in ambush: unseen for fifteen seconds, or until she
-- strikes or is struck — whichever comes first ends it.
define_entity_buff("ambushing", {
    lasting = { ticks = 300 },
    stack = "refresh",
    effects = { "conceal" },
    interrupted_by = { "attack", "hit" },
})
define_skill("ambush", {
    caster = "entity",
    cooldown = 400,
    effect = { apply_buff = { buff = "ambushing", on = "caster" } },
})
-- Dash: the huntress leaps to a cell her side sees within four of where
-- she stands, at once and without stopping to cast; whatever she was
-- doing ends where she lands.
define_skill("dash", {
    caster = "entity",
    cooldown = 100,
    cast = "transient",
    effect = { relocate = {
        journey = { from_caster = { party = "caster", to = { aim = { kind = "ground", range = 4 } } } },
        landing = "sighted",
    } },
})
-- Two seconds standing still and a huntress is not there to an enemy
-- without detection; a walk or a swing shows her, a dash does not.
define_entity_buff("shadowmeld", {
    lasting = { as_long_as = { idle_for = 40 } },
    stack = "ignore",
    effects = { "conceal" },
})
define_entity("huntress", {
    race = "elves",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.35", turn_rate = 30, pivot_rate = 30, weight = 2,
        damage = 9, attack_range = 1, acquire_range = 6, attack_period = 5, damage_point = 2,
        -- A scout that looks a level up: onto a plateau from the low
        -- ground below it, though not past a standing stone.
        sight_range = 9, sees_up = 1,
        supply_cost = 1,
        cargo_size = 1,
    },
    pools = { health = { maximum = 55 } },
    dying = FALLS,
    tags = { "biological" },
    attack = { targets = GROUND },
    price = { gold = 90, wood = 10 },
    train_time = 55,
    selection = { priority = 10 },
    skills = { "ambush", "dash" },
    passives = { "shadowmeld" },
})

-- At sea, with every cell it stands on deep water, the naga swims half
-- again as fast as it walks.
define_entity_buff("swimming", {
    lasting = { as_long_as = { over = DEEP_WATER, coverage = "every", layers = GROUND } },
    stack = "ignore",
    effects = { { stats = { { entity_stat = "speed", op = "percent", value = "0.5" } } } },
})
-- Over deep water alone the naga dives out of sight of an enemy without
-- detection, going on with whatever it was doing as it dives; it surfaces
-- when it wades out or throws its spear.
define_entity_buff("submerged", {
    lasting = { as_long_as = { over = DEEP_WATER, coverage = "every", layers = GROUND } },
    stack = "ignore",
    effects = { "conceal" },
    interrupted_by = { "attack" },
})
define_skill("submerge", {
    caster = "entity",
    cooldown = 200,
    cast = "transient",
    requires = { { over = DEEP_WATER, coverage = "every", layers = GROUND } },
    effect = { apply_buff = { buff = "submerged", on = "caster" } },
})
-- The naga walks the land and swims deep water alike: the one elven body
-- the sea and the rivers do not stop. Its spear reaches what stands on the
-- ground or floats, nothing that flies.
define_entity("naga", {
    race = "elves",
    location = { domain = "amphibious", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.3", turn_rate = 24, pivot_rate = 24, weight = 3,
        damage = 11, attack_range = 3, acquire_range = 6, attack_period = 14, damage_point = 5,
        sight_range = 8,
        supply_cost = 2,
        cargo_size = 1,
    },
    pools = { health = { maximum = 90 } },
    dying = FALLS,
    tags = { "biological" },
    attack = { targets = GROUND, projectile = "arrow" },
    price = { gold = 120, wood = 30 },
    train_time = 70,
    selection = { priority = 10 },
    skills = { "submerge" },
    passives = { "swimming" },
})
