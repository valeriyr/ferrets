-- The hall — a hatchery, and the hive it grows into — bears larvae, and
-- larvae are what every swarm unit grows from inside an egg: the pit only
-- unlocks the swarmling. A drone is spent on what it builds: it walks to
-- the site, pays, and becomes the structure going up, so the swarm has no
-- repairers. Every structure but the hall and the burrow must stand on
-- creep; the hall itself spreads it, at full reach when it is placed by
-- the map, and from three cells a cell every third of a second when it is
-- built, showing a patch under itself while still going up. Structures
-- left off creep waste away once built; a larva off creep is gone in a
-- second; swarmlings run a third faster on anyone's creep.

-- The swarm builds on creep it spreads.
define_race("swarm")

-- Creep covers the ground and recedes ring by ring, half a second a ring,
-- once nothing sustains it, and whoever spreads it sees every cell of it;
-- it spreads on the ground alone, so nothing in the air answers to it.
define_field("creep", { terrains = LAND, spreads_on = GROUND, decay = { cycle = 10 }, watches = { of = "own" } })

-- What a structure that will not stand on creep declares.
local NOT_ON_CREEP = { forbids = "creep" }

local ON_CREEP = { requires = "creep", of = RELATIONS.EVERY, coverage = "every" }
local WITHERS_OFF_CREEP = { field = "creep", of = RELATIONS.EVERY, coverage = "any",
    holds_while = "risen",
    outside = { {
        stats = { { entity_stat = "health_drain", op = "flat", value = "0.2" } },
    } } }
local DIES_OFF_CREEP = { field = "creep", of = RELATIONS.EVERY, coverage = "any", outside = { {
    stats = { { entity_stat = "health_drain", op = "flat", value = "1.25" } },
} } }

-- What every swarm structure is full of: spawn too young to be a
-- swarmling, which lives twenty seconds and is gone. It costs no supply,
-- is trained by nothing, and leaves no body — there was never enough of it
-- to bury.
define_entity("hatchling", {
    race = "swarm",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.32", turn_rate = 30, pivot_rate = 30, weight = 1,
        damage = 4, attack_range = 1, acquire_range = 5, attack_period = 6, damage_point = 2,
        sight_range = 6,
        lifetime = 400,
        cargo_size = 1,
    },
    pools = { health = { maximum = 25 } },
    dying = { time = 1 },
    tags = { "biological" },
    attack = { targets = GROUND },
    selection = { priority = 10 },
    field_effects = {
        { field = "creep", of = RELATIONS.EVERY, coverage = "any", inside = { {
            stats = { { entity_stat = "speed", op = "percent", value = "0.3" } },
        } } },
    },
})

-- What a swarm structure is holding when it falls, and only when something
-- kills it — a building called off or withered away has nothing left in
-- it. The demo's one death that hands on units rather than a body.
local BURSTS = { { entity = "hatchling", count = 2, on = { "killed" } } }

-- The hatchery is the swarm's first hall. Five spots along the ground at
-- its southern foot, one row outside the footprint, are where its larvae
-- crawl; four sit at once, so one larva given back by a canceled egg
-- always finds a seat. A larva waits the tick the hall stands, then one
-- comes every eleven seconds while fewer than three crawl it. Larvae
-- outlive the hall: they are set down beside its ruin, keep their
-- growths, wither with the creep once nothing sustains it, and are taken
-- in by any hall of theirs within four cells that has a seat free. Once
-- the pit stands the hatchery grows into a hive inside a cocoon whose own
-- berths carry the larvae across.
local BROOD_BERTHS = { brood = { points = {
    { "0.5", "3.5" }, { "1.0", "3.5" }, { "1.5", "3.5" }, { "2.0", "3.5" }, { "2.5", "3.5" },
}, slots = 4 } }
local RESEATS_NEARBY = { linger = { reseat = { distance = 4 } } }
-- A hall's creep reaches as far as its creep spread, ten cells, and
-- fertile creep, researched at a hall, carries every hall's four further.
define_entity_stat("creep_spread", 0)
local CREEP_AREA = { stat = "creep_spread" }
local CREEP_GROWTH = { cycle = 6, starts_at = 3 }
local CREEP_SPREAD = { { field = "creep", area = CREEP_AREA, growth = CREEP_GROWTH, while_rising = "nothing", while_disabled = "full" } }
define_player_buff("fertile_creep", {
    stack = "ignore",
    entity_modifiers = { {
        stats = { { entity_stat = "creep_spread", op = "flat", value = "4" } },
    } },
})
define_research("fertile_creep", {
    price = { gold = 100, wood = 50 },
    time = 150,
    buff = "fertile_creep",
})

-- Burrowing, researched at the hall: a swarmling digs in where it stands
-- and lies unseen until a detector passes over it.
define_research("burrow", {
    price = { gold = 100 },
    time = 150,
})

define_entity("hatchery", {
    race = "swarm",
    location = { domain = "land", size = { 3, 3 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 9, supply_provided = 10, creep_spread = 10 },
    pools = { health = { maximum = 800 } },
    dying = { time = 2, leaves = BURSTS },
    price = { gold = 400 },
    rise = { time = 200, pools = { health = "initial" } },
    resource_storage = { "gold", "wood" },
    tags = { "building" },
    berths = BROOD_BERTHS,
    breeder = { breeds = "larva", period = 220, limit = 3, initial = 1, orphans = RESEATS_NEARBY },
    researcher = { "burrow", "fertile_creep" },
    field_sources = {
        { field = "creep", area = CREEP_AREA, growth = CREEP_GROWTH, while_rising = { held = 1 }, while_disabled = "full" },
    },
    morphs = {
        { into = "hive", land_pool_carry = { health = "full" },
          via = { form = "hive_cocoon", enter_pool_carry = { health = "full" }, interrupted = { reverts = { health = "restore" } } },
          time = 200, placement = "reserve", cancel = "refundable", reason = "change", cost = { resources = { gold = 150, wood = 100 } },
          requires = { { entity_type = "spawning_pit" } } },
    },
})

-- The cocoon keeps the hall's creep, storage, headroom and berths, so the
-- larvae keep crawling its foot; it breeds none while it is worn.
define_entity("hive_cocoon", {
    race = "swarm",
    location = { domain = "land", size = { 3, 3 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 9, supply_provided = 10, creep_spread = 10 },
    pools = { health = { maximum = 800 } },
    dying = { time = 2, leaves = BURSTS },
    resource_storage = { "gold", "wood" },
    tags = { "building" },
    berths = BROOD_BERTHS,
    field_sources = CREEP_SPREAD,
})

-- The hive breeds faster, opens with two larvae, and is what a ravager
-- takes to grow.
define_entity("hive", {
    race = "swarm",
    location = { domain = "land", size = { 3, 3 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 10, supply_provided = 10, creep_spread = 10 },
    pools = { health = { maximum = 1000 } },
    dying = { time = 2, leaves = BURSTS },
    -- Nothing builds a hive: it carries the hatchery's price and the
    -- growth's on top of it, over the raising and the growing together.
    price = { gold = 550, wood = 100 },
    rise = { time = 400, pools = { health = "initial" } },
    resource_storage = { "gold", "wood" },
    tags = { "building" },
    berths = BROOD_BERTHS,
    breeder = { breeds = "larva", period = 180, limit = 3, initial = 2, orphans = RESEATS_NEARBY },
    researcher = { "burrow", "fertile_creep" },
    field_sources = CREEP_SPREAD,
})

-- A larva is what the swarm makes its units from. It crawls its hall's
-- brood berths holding no cells, cannot be moved, and does not survive
-- off creep: a drain empties its pool in a second, fast but watchable.
-- Each growth pays the unit's price and holds its supply from the first
-- tick; a growth called off gives the larva back.
define_entity("larva", {
    race = "swarm",
    location = { domain = "ground", size = 1, solidity = "passable", occupancy = "static" },
    stats = { armor = 10, sight_range = 1 },
    pools = { health = { maximum = 25 } },
    dying = { time = 1 },
    tags = { "biological" },
    selection = { priority = 1 },
    broodling = { berths = "brood", stance = { roaming = { speed = "0.05", dwell = 40 } } },
    field_effects = { DIES_OFF_CREEP },
    morphs = {
        { into = "drone", land_pool_carry = { health = "full" },
          via = { form = "egg", enter_pool_carry = { health = "full" }, interrupted = { reverts = { health = "restore" } } },
          time = 40, placement = "nearby", cancel = "refundable", reason = "production", cost = { resources = { gold = 50 } } },
        { into = "swarmling", land_pool_carry = { health = "full" },
          via = { form = "egg", enter_pool_carry = { health = "full" }, interrupted = { reverts = { health = "restore" } } },
          time = 40, placement = "nearby", cancel = "refundable", reason = "production", cost = { resources = { gold = 50 } },
          requires = { { entity_type = "spawning_pit" } } },
        { into = "overlord", land_pool_carry = { health = "full" },
          via = { form = "egg", enter_pool_carry = { health = "full" }, interrupted = { reverts = { health = "restore" } } },
          time = 60, placement = "nearby", cancel = "refundable", reason = "production", cost = { resources = { gold = 100 } } },
        { into = "tusker", land_pool_carry = { health = "full" },
          via = { form = "egg", enter_pool_carry = { health = "full" }, interrupted = { reverts = { health = "restore" } } },
          time = 80, placement = "nearby", cancel = "refundable", reason = "production",
          cost = { resources = { gold = 275, wood = 200 } },
          requires = { { entity_type = "tusker_cavern" } } },
    },
})

-- The overlord feeds the swarm the way a farm does, from the air: a slow
-- floating sac the size of a building that needs no creep under it — and
-- the swarm's eyes for what hides: it sees through cloaks as far as it
-- sees at all.
define_entity("overlord", {
    race = "swarm",
    location = { domain = "air", size = { 2, 2 }, solidity = "solid", occupancy = { claim = { radius = "1" } } },
    movement = MOVER,
    stats = {
        speed = "0.2", turn_rate = 4, pivot_rate = 6, pivot_angle = 90, weight = 6, armor = 1, sight_range = 8, supply_provided = 6,
    },
    pools = { health = { maximum = 200 } },
    dying = { time = 2 },
    tags = { "biological" },
    field_sources = {
        { field = "true_sight", area = 8, growth = "instant", while_rising = "nothing", while_disabled = "nothing" },
    },
})

-- The egg stands on the ground and neither moves nor fights; it blocks
-- the cell it sits on until it opens.
define_entity("egg", {
    race = "swarm",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = "static" },
    stats = { armor = 10, sight_range = 1 },
    pools = { health = { maximum = 200 } },
    dying = { time = 1 },
    tags = { "biological" },
    selection = { priority = 1 },
})

-- Drones spew a patch of creep on any cell, seen or not, which lets the
-- swarm plant a tumor away from home. The patch has nothing sustaining it,
-- so it recedes unless a tumor takes root on it in time.
define_skill("spew_creep", {
    caster = "entity",
    cooldown = 200,
    effect = { field = { at = "ground", field = "creep", area = 2, action = "cover" } },
})
define_entity("drone", {
    race = "swarm",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.3", turn_rate = 30, pivot_rate = 30, weight = 1, sight_range = 4,
        build_range = 1, harvest_range = 1,
        supply_cost = 1,
        cargo_size = 1,
    },
    pools = { health = { maximum = 30 } },
    dying = FALLS,
    builder = { builds = { "hatchery", "tumor", "spawning_pit", "acid_nest", "tusker_cavern", "warren", "tunnel" }, attendance = "consumed" },
    tags = { "biological" },
    skills = { "spew_creep" },
    resource_carrier = {
        gold = { capacity = 5, time = 20, presence = { hidden = { crew = 1 } } },
        wood = { capacity = 5, time = 20, presence = { hidden = { crew = 1 } } },
    },
})

-- A tumor is cheap, small, and only ever planted on creep; it spreads a
-- patch of its own so the creep can be walked outward tumor by tumor. It
-- barely sees past itself: the creep is what watches.
define_entity("tumor", {
    race = "swarm",
    location = { domain = "land", size = 1, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 1 },
    pools = { health = { maximum = 50 } },
    dying = { time = 2 },
    price = { gold = 25 },
    rise = { time = 40, pools = { health = "initial" } },
    tags = { "building" },
    field_placement = { ON_CREEP },
    field_sources = {
        { field = "creep", area = 6, growth = { cycle = 8, starts_at = 1 }, while_rising = "nothing", while_disabled = "full" },
    },
})

define_entity("spawning_pit", {
    race = "swarm",
    location = { domain = "land", size = { 3, 3 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 6 },
    pools = { health = { maximum = 500 } },
    dying = { time = 2, leaves = BURSTS },
    price = { gold = 200, wood = 100 },
    rise = { time = 120, pools = { health = "initial" } },
    tags = { "building" },
    field_placement = { ON_CREEP },
    field_effects = { WITHERS_OFF_CREEP },
})

-- The acid nest, raised once the pit stands, lets a swarmling grow into
-- a burster.
define_entity("acid_nest", {
    race = "swarm",
    location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 6 },
    pools = { health = { maximum = 400 } },
    dying = { time = 2, leaves = BURSTS },
    price = { gold = 100, wood = 50 },
    rise = { time = 80, pools = { health = "initial" } },
    tags = { "building" },
    requires = { { entity_type = "spawning_pit" } },
    field_placement = { ON_CREEP },
    field_effects = { WITHERS_OFF_CREEP },
})

-- The tusker cavern, raised once the hive stands, lets a larva grow into
-- a tusker.
define_entity("tusker_cavern", {
    race = "swarm",
    location = { domain = "land", size = { 3, 3 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 6 },
    pools = { health = { maximum = 600 } },
    dying = { time = 2, leaves = BURSTS },
    price = { gold = 150, wood = 200 },
    rise = { time = 160, pools = { health = "initial" } },
    tags = { "building" },
    requires = { { entity_type = "hive" } },
    field_placement = { ON_CREEP },
    field_effects = { WITHERS_OFF_CREEP },
})

-- The warren: one passage under the creep for every swarm unit its owner
-- sends down, let out at the warren or at any burrow it raises. Whoever is
-- inside is lost with the last way out.
define_network("warren", {
    carries = { tags = { "biological" } }, boarding = "own", capacity = 40, fate = "destroy",
})

-- A burrow breaks ground wherever its side sees, and spreads a little
-- creep of its own. Told to unload at a point, a warren mouth lets its
-- swarm out near that point, up to three cells off.
define_entity("burrow", {
    race = "swarm",
    location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 6, load_range = 1, load_period = 2, unload_range = 3, unload_period = 4 },
    pools = { health = { maximum = 300 } },
    dying = { time = 2 },
    -- Raised by the warren, it breaks ground over three seconds, from a
    -- quarter of its health, and is no way out until it has.
    rise = { time = 60, pools = { health = { follows_work_from = { share = "0.25" } } } },
    tags = { "building" },
    gateway = { network = "warren", doors = "both" },
    field_sources = {
        { field = "creep", area = 3, growth = "instant", while_rising = "nothing", while_disabled = "full" },
    },
    -- Uprooting takes two seconds and cannot be called off; the burrow
    -- stops being a way out of the warren, and if it was the last one,
    -- whoever is inside is lost.
    morphs = {
        { into = "burrower", land_pool_carry = { health = "clamp" },
          time = 40,
          placement = "reserve",
          cancel = "committed",
          reason = "change" },
    },
})

-- An uprooted burrow: a slow, armored worm that carries a way out of
-- the warren to wherever it digs in again, three seconds that cannot be
-- called off. While it crawls, nobody comes out of it.
define_entity("burrower", {
    race = "swarm",
    location = { domain = "ground", size = { 2, 2 }, solidity = "solid", occupancy = { claim = { radius = "1" } } },
    movement = MOVER,
    stats = {
        speed = "0.15", turn_rate = 12, pivot_rate = 12, weight = 6,
        armor = 2,
        sight_range = 7,
    },
    pools = { health = { maximum = 300 } },
    dying = { time = 2 },
    selection = { priority = 6 },
    morphs = {
        { into = "burrow", land_pool_carry = { health = "clamp" },
          time = 60,
          placement = "reserve",
          cancel = "committed",
          reason = "change" },
    },
})

define_skill("raise_burrow", {
    caster = "entity",
    cooldown = 280,
    cost = { resources = { gold = 75, wood = 75 } },
    -- The warren digs toward the spot for two seconds, paid as it starts;
    -- called off before the burrow breaks ground, the gold and wood come
    -- back.
    cast = { point = 40, period = 40, pays = "start", refund = "full" },
    -- A burrow breaks ground where it is put, on any cell its side sees
    -- however far from the warren, as a burrower digs in wherever it
    -- stands.
    effect = { summon = {
        at = { kind = "ground" },
        entity = "burrow",
        count = 1,
        placement = "exact",
        landing = "sighted",
        arrives = "rising",
    } },
})

define_entity("warren", {
    race = "swarm",
    location = { domain = "land", size = { 3, 3 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 7, load_range = 1, load_period = 2, unload_range = 3, unload_period = 4 },
    pools = { health = { maximum = 600 } },
    dying = { time = 2, leaves = BURSTS },
    price = { gold = 150, wood = 150 },
    rise = { time = 100, pools = { health = "initial" } },
    tags = { "building" },
    field_placement = { ON_CREEP },
    field_effects = { WITHERS_OFF_CREEP },
    gateway = { network = "warren", doors = "both" },
    skills = { "raise_burrow" },
})

-- A tunnel digs its own other end anywhere on creep it can see; whoever
-- steps in comes out at the other end at once. A tunnel whose other end
-- is lost stands, free to dig another.
define_tunnel("tunnel", {
    carries = { tags = { "biological" } }, boarding = "own", other_end_lost = "stands", passage = "crosses",
})

define_entity("tunnel", {
    race = "swarm",
    location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 6, load_range = 1, load_period = 1, unload_range = 1, build_range = 40 },
    pools = { health = { maximum = 250 } },
    dying = { time = 2 },
    price = { gold = 100, wood = 50 },
    rise = { time = 80, pools = { health = "initial" } },
    tags = { "building" },
    field_placement = { ON_CREEP },
    field_effects = { WITHERS_OFF_CREEP },
    gateway = { tunnel = "tunnel", doors = "both" },
    builder = { builds = { "tunnel" }, attendance = "unattended" },
})

define_entity("swarmling", {
    race = "swarm",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.3", turn_rate = 30, pivot_rate = 30, weight = 2,
        damage = 5, attack_range = 1, acquire_range = 5, attack_period = 4, damage_point = 2,
        sight_range = 8,
        supply_cost = 1,
        cargo_size = 1,
    },
    pools = { health = { maximum = 35, regen = "0.05" } },
    dying = FALLS,
    tags = { "biological" },
    attack = { targets = GROUND },
    selection = { priority = 10 },
    field_effects = {
        { field = "creep", of = RELATIONS.EVERY, coverage = "any", inside = { {
            stats = { { entity_stat = "speed", op = "percent", value = "0.3" } },
        } } },
    },
    -- A swarmling grows into a ravager inside a cocoon: three seconds
    -- wrapped up and helpless but thick-skinned, for a price the hive's
    -- presence unlocks, and the price comes back if the growth is called
    -- off; the ravager lands on the nearest ground that takes it.
    morphs = {
        { into = "ravager", land_pool_carry = { health = "full" },
          via = { form = "cocoon", enter_pool_carry = { health = "full" }, interrupted = { reverts = { health = "restore" } } },
          time = 60,
          placement = "nearby",
          cancel = "refundable",
          cost = { resources = { gold = 25, wood = 25 } },
          requires = { { entity_type = "hive" } } },
        -- A burster takes a moment in the cocoon, once the acid nest
        -- stands.
        { into = "burster", land_pool_carry = { health = "full" },
          via = { form = "cocoon", enter_pool_carry = { health = "full" }, interrupted = { reverts = { health = "restore" } } },
          time = 20,
          placement = "nearby",
          cancel = "refundable",
          cost = { resources = { gold = 25, wood = 25 } },
          requires = { { entity_type = "acid_nest" } } },
        -- Digging in takes a moment and cannot be called off; the ground
        -- it digs into is the ground it stands on, judged as it lands:
        -- underfoot, the burrowed form holds no cells to keep ahead.
        { into = "swarmling_burrowed", land_pool_carry = { health = "clamp" },
          time = 12,
          placement = "revalidate",
          cancel = "committed",
          reason = "change",
          requires = { { research = "burrow" } } },
    },
})

-- A burrowed swarmling: under the ground, so others walk over it and no
-- side but its own sees it without a detector. It neither moves nor
-- bites, heals faster than one above ground, and is dug out — onto the
-- nearest free ground, since something may stand on top of it — by the
-- change back.
define_entity("swarmling_burrowed", {
    race = "swarm",
    -- Underfoot: a swarmling walks over what has dug in, and nothing is
    -- raised on top of it.
    location = { domain = "ground", size = 1, solidity = "underfoot", occupancy = { claim = { radius = "0.5" } } },
    stats = {
        sight_range = 6,
        supply_cost = 1,
    },
    pools = { health = { maximum = 35, regen = "0.15" } },
    concealment = "concealed",
    dying = FALLS,
    tags = { "biological" },
    selection = { priority = 10 },
    morphs = {
        { into = "swarmling", land_pool_carry = { health = "clamp" },
          time = 12,
          placement = "nearby",
          cancel = "committed",
          reason = "change" },
    },
})

-- The cocoon neither moves nor fights; it only endures until it opens,
-- holding the ravager's supply the while.
define_entity("cocoon", {
    race = "swarm",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = "static" },
    stats = { armor = 3, sight_range = 2 },
    pools = { health = { maximum = 120 } },
    dying = { time = 2 },
    tags = { "biological" },
})

-- What comes out: heavier, harder-hitting, slower, and twice the mouth
-- to feed.
define_entity("ravager", {
    race = "swarm",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.25", turn_rate = 24, pivot_rate = 24, weight = 3,
        damage = 12, attack_range = 1, acquire_range = 5, attack_period = 6, damage_point = 3,
        armor = 1,
        sight_range = 8,
        supply_cost = 2,
        cargo_size = 1,
    },
    pools = { health = { maximum = 90, regen = "0.05" } },
    dying = FALLS,
    tags = { "biological" },
    attack = { targets = GROUND },
    selection = { priority = 12 },
    field_effects = {
        { field = "creep", of = RELATIONS.EVERY, coverage = "any", inside = { {
            stats = { { entity_stat = "speed", op = "percent", value = "0.3" } },
        } } },
    },
})

-- The burster: a small rolling sac of acid, drawn one cell wide, whose
-- body is two: on a continuous map it plugs a two-cell gap alone and
-- shoves like a body that size. Fast, and faster on creep.
define_entity("burster", {
    race = "swarm",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "1" } } },
    movement = MOVER,
    stats = {
        speed = "0.35", turn_rate = 30, pivot_rate = 30, weight = 4,
        damage = 16, attack_range = 1, acquire_range = 5, attack_period = 6, damage_point = 3,
        sight_range = 8,
        supply_cost = 1,
        cargo_size = 1,
    },
    pools = { health = { maximum = 30, regen = "0.05" } },
    dying = FALLS,
    tags = { "biological" },
    attack = { targets = GROUND },
    selection = { priority = 11 },
    field_effects = {
        { field = "creep", of = RELATIONS.EVERY, coverage = "any", inside = { {
            stats = { { entity_stat = "speed", op = "percent", value = "0.3" } },
        } } },
    },
})

-- The tusker: a hulking tusked beast drawn three cells wide on a body of
-- one: on a continuous map it slips through a one-cell gap its look
-- seems to fill; on a cell map it is the 3×3 it looks. Slow, armored,
-- heavy enough to shove smaller bodies aside — an enemy's as well as its
-- own side's: a player's juggernaut, jostling every body of its
-- precedence.
define_entity("tusker", {
    race = "swarm",
    location = { domain = "ground", size = { 3, 3 }, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = { precedence = DEFAULT_PRECEDENCE, jostles = RELATIONS.EVERY },
    stats = {
        speed = "0.2", turn_rate = 8, pivot_rate = 8, weight = 10,
        damage = 25, attack_range = 1, acquire_range = 5, attack_period = 10, damage_point = 4,
        armor = 2,
        sight_range = 8,
        supply_cost = 6,
        cargo_size = 4,
    },
    pools = { health = { maximum = 400, regen = "0.05" } },
    dying = FALLS,
    tags = { "biological" },
    attack = { targets = GROUND },
    selection = { priority = 13 },
})
