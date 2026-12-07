-- Every structure but the nexus and the pylon must be warped in with its
-- whole footprint inside the conclave's own power, and stands idle — no
-- training, no firing — while it is not. The nexus and the pylons project that
-- power. A probe only places a structure and leaves: the warp-in finishes
-- on its own, so no probe ever stands at a site or mends anything. Nothing
-- of the conclave's is built on creep, and a pylon that finishes burns
-- away creep nothing sustains around it.

-- The conclave builds in the power its pylons project.
define_race("conclave")

-- Power is there while its pylon stands and gone the tick it falls, for
-- whatever stands or flies in it.
define_field("power", { terrains = LAND, spreads_on = GROUND | AIR, decay = "instant" })

-- The veil an arbiter casts over the ground and the air it flies over:
-- gone the tick it moves on, seeing nothing, detecting nothing; what it
-- does for those inside is theirs to declare.
define_field("veil", { terrains = "any", spreads_on = GROUND | AIR, decay = "instant" })

local POWERED = { requires = "power", of = "own", coverage = "every" }
local UNPOWERED_IDLES = { field = "power", of = "own", coverage = "every", outside = { "disable" } }

-- Every conclave unit but the arbiter itself declares that the veil of
-- its own side, or an ally's, conceals it while it stands inside.
local VEILED = { field = "veil", of = RELATIONS.FRIENDLY, coverage = "every", inside = { "conceal" } }

define_entity("nexus", {
    race = "conclave",
    location = { domain = "land", size = { 3, 3 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 9, supply_provided = 10 },
    pools = { health = { maximum = 800 } },
    dying = { time = 2 },
    price = { gold = 400 },
    rise = { time = 200, pools = { health = "initial" } },
    trainer = { trains = { "probe" } },
    resource_storage = { "gold", "wood" },
    tags = { "building" },
    field_placement = { NOT_ON_CREEP },
    field_sources = {
        { field = "power", area = 7, growth = "instant", while_rising = "nothing", while_disabled = "nothing" },
    },
})

-- Probes purge creep nothing sustains from any cell they can see, the way
-- a finished pylon does around itself.
define_skill("purge_creep", {
    caster = "entity",
    cooldown = 200,
    effect = { field = { at = "ground", field = "creep", area = 3, action = "clear" } },
})
define_entity("probe", {
    race = "conclave",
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
    price = { gold = 50 },
    train_time = 40,
    builder = { builds = { "nexus", "pylon", "gateway", "photon_cannon" }, attendance = "unattended" },
    tags = { "biological" },
    skills = { "purge_creep" },
    field_effects = { VEILED },
    resource_carrier = {
        gold = { capacity = 5, time = 20, presence = { hidden = { crew = 1 } } },
        wood = { capacity = 5, time = 20, presence = { present = { crew = 1 } } },
    },
})

define_entity("pylon", {
    race = "conclave",
    location = { domain = "land", size = 1, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 6, supply_provided = 6 },
    pools = { health = { maximum = 200 } },
    dying = { time = 2 },
    price = { gold = 60 },
    rise = { time = 50, pools = { health = "initial" } },
    tags = { "building" },
    field_placement = { NOT_ON_CREEP },
    field_sources = {
        { field = "power", area = 6, growth = "instant", while_rising = "nothing", while_disabled = "nothing" },
    },
    on_stand = {
        { field = { field = "creep", area = 6, action = "clear" } },
    },
})

define_entity("gateway", {
    race = "conclave",
    location = { domain = "land", size = { 3, 3 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 6 },
    pools = { health = { maximum = 500 } },
    dying = { time = 2 },
    price = { gold = 200, wood = 100 },
    rise = { time = 120, pools = { health = "initial" } },
    repair_ratio = "0.5",
    trainer = {
        trains = { "zealot", "stalker", "stilt_walker", "dark_templar", "observer", "arbiter", "binder" },
    },
    tags = { "building" },
    field_placement = { POWERED, NOT_ON_CREEP },
    field_effects = { UNPOWERED_IDLES },
    -- Turning into a warp gate takes five seconds and gives up the
    -- queue; the gate warps its units in instead.
    morphs = {
        { into = "warp_gate", land_pool_carry = { health = "clamp" },
          time = 100,
          placement = "reserve",
          cancel = "refundable",
          reason = "change" },
    },
})

-- A warp gate warps its units in rather than training them: the player
-- picks a powered cell the side sees, the unit rises there at once over
-- its own rise time, and the gate cools down for the unit's train time.
-- It turns back into a gateway the same way it became one.
define_entity("warp_gate", {
    race = "conclave",
    location = { domain = "land", size = { 3, 3 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 6 },
    pools = { health = { maximum = 500 } },
    dying = { time = 2 },
    warper = {
        warps = { "zealot", "stalker" },
        within = { POWERED },
        landing = "sighted",
    },
    tags = { "building" },
    field_placement = { POWERED, NOT_ON_CREEP },
    field_effects = { UNPOWERED_IDLES },
    morphs = {
        { into = "gateway", land_pool_carry = { health = "clamp" },
          time = 100,
          placement = "reserve",
          cancel = "refundable",
          reason = "change" },
    },
})

-- A unit warping in stands in the open with no armor at all until it
-- has finished arriving.
define_entity_buff("warping_in", {
    lasting = { as_long_as = { unless = "risen" } },
    stack = "ignore",
    effects = { { stats = { { entity_stat = "armor", op = "percent", value = "-1" } } } },
})

define_entity("photon_cannon", {
    race = "conclave",
    location = { domain = "land", size = 1, solidity = "solid", occupancy = "static" },
    stats = { armor = 1,
        damage = 12, attack_range = 6, acquire_range = 7, attack_period = 20, damage_point = 5,
        sight_range = 8,
    },
    pools = { health = { maximum = 300 } },
    dying = { time = 2 },
    price = { gold = 120 },
    rise = { time = 80, pools = { health = "initial" } },
    tags = { "building" },
    attack = { targets = GROUND | AIR, projectile = "arrow" },
    field_placement = { POWERED, NOT_ON_CREEP },
    field_effects = { UNPOWERED_IDLES },
    -- The cannon is the conclave's standing detector: a shorter reach
    -- than its eyes, as a turret's is.
    field_sources = {
        { field = "true_sight", area = 7, growth = "instant", while_rising = "nothing", while_disabled = "nothing" },
    },
})

define_entity("zealot", {
    race = "conclave",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.3", turn_rate = 30, pivot_rate = 30, weight = 3,
        damage = 8, attack_range = 1, acquire_range = 5, attack_period = 5, damage_point = 2,
        armor = 1,
        sight_range = 8,
        supply_cost = 1,
        cargo_size = 1,
    },
    pools = { health = { maximum = 60 } },
    dying = FALLS,
    tags = { "biological" },
    attack = { targets = GROUND },
    price = { gold = 100 },
    train_time = 60,
    -- Warped in, it rises from a quarter of its health over four seconds.
    rise = { time = 80, pools = { health = { follows_work_from = { share = "0.25" } } } },
    passives = { "warping_in" },
    selection = { priority = 10 },
    field_effects = { VEILED },
})

-- Blink: the stalker steps to a cell its side sees, at once; blocked
-- there, it lands on the free cell nearest the side it came from.
define_skill("blink", {
    caster = "entity",
    cooldown = 140,
    effect = { relocate = {
        journey = { from_caster = { party = "caster", to = { aim = { kind = "ground", range = 8 } } } },
        landing = "sighted",
    } },
})
define_entity("stalker", {
    race = "conclave",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.3", turn_rate = 30, pivot_rate = 30, weight = 3,
        damage = 10, attack_range = 5, acquire_range = 6, attack_period = 20, damage_point = 4,
        armor = 1,
        sight_range = 9,
        supply_cost = 2,
        cargo_size = 1,
    },
    pools = { health = { maximum = 80 } },
    dying = FALLS,
    tags = { "mechanical" },
    attack = { targets = GROUND | AIR, projectile = "arrow" },
    price = { gold = 125, wood = 50 },
    train_time = 70,
    rise = { time = 80, pools = { health = { follows_work_from = { share = "0.25" } } } },
    passives = { "warping_in" },
    selection = { priority = 10 },
    skills = { "blink" },
    field_effects = { VEILED },
})

-- The stilt walker: tall legs carry it up and down a cliff of one level
-- where everything else on the ground needs a ramp, and it is tall
-- enough for anti-air to reach. It takes two cells each way, so it can
-- stand across a cliff's edge mid-stride.
define_entity("stilt_walker", {
    race = "conclave",
    location = { domain = "striding", size = { 2, 2 }, solidity = "solid", occupancy = { claim = { radius = "1" } } },
    movement = MOVER,
    targetable = GROUND | AIR,
    stats = {
        speed = "0.2", turn_rate = 20, pivot_rate = 20, weight = 8,
        damage = 18, attack_range = 6, acquire_range = 7, attack_period = 30, damage_point = 6,
        armor = 1,
        sight_range = 10,
        supply_cost = 4,
    },
    pools = { health = { maximum = 200 } },
    dying = FALLS,
    tags = { "mechanical" },
    attack = { targets = GROUND, projectile = "arrow" },
    price = { gold = 300, wood = 200 },
    train_time = 120,
    selection = { priority = 10 },
    field_effects = { VEILED },
})

-- Swap: the dark templar and one of its side's units trade places at
-- once; if either would fit nowhere, nothing happens.
define_skill("swap", {
    caster = "entity",
    cooldown = 200,
    effect = { relocate = {
        journey = { swap = { kind = "own", only = { tags = { "biological", "mechanical" } }, range = 10 } },
        landing = "anywhere",
    } },
})
-- The dark templar is never seen by an enemy without a detector, and
-- nothing it does gives it away: it walks, swings and kills under the
-- cloak it was born with.
define_entity("dark_templar", {
    race = "conclave",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.3", turn_rate = 30, pivot_rate = 30, weight = 3,
        damage = 20, attack_range = 1, acquire_range = 5, attack_period = 20, damage_point = 6,
        armor = 1,
        sight_range = 8,
        supply_cost = 2,
        cargo_size = 1,
    },
    pools = { health = { maximum = 80 } },
    concealment = "concealed",
    dying = FALLS,
    tags = { "biological" },
    attack = { targets = GROUND },
    price = { gold = 125, wood = 50 },
    train_time = 75,
    selection = { priority = 10 },
    skills = { "swap" },
    field_effects = { VEILED },
})

-- The observer: a cloaked eye that flies, with no weapon, that sees what
-- hides as far as it sees at all — the thing that finds the other side's
-- observer.
define_entity("observer", {
    race = "conclave",
    location = { domain = "air", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.35", turn_rate = 30, pivot_rate = 30, weight = 1,
        sight_range = 9,
        supply_cost = 1,
    },
    pools = { health = { maximum = 40 } },
    concealment = "concealed",
    dying = { time = 2 },
    tags = { "mechanical" },
    price = { gold = 50, wood = 50 },
    train_time = 50,
    selection = { priority = 5 },
    field_sources = {
        { field = "true_sight", area = 9, growth = "instant", while_rising = "nothing", while_disabled = "nothing" },
    },
    field_effects = { VEILED },
})

-- Recall: every unit of the arbiter's side standing near the aim is
-- called back around the arbiter, buildings left where they stand; one
-- that fits nowhere stays.
define_skill("recall", {
    caster = "entity",
    cooldown = 0,
    cost = { energy = "150" },
    cast = { point = 26, period = 26, pays = "start", refund = "full" },
    effect = { relocate = {
        journey = { from_aim = {
            party = { around = {
                at = "ground", area = 2, relations = "own",
                kinds = { tags = { "biological", "mechanical" } },
                sight = "seen", count = "all", shortfall = "leave",
            } },
            to = "caster",
        } },
        landing = "anywhere",
    } },
})
-- Drag in: up to four enemy units the arbiter's side makes out near the
-- aim are pulled in around the arbiter; a cloaked one it does not detect
-- stays where it is.
define_skill("drag_in", {
    caster = "entity",
    cooldown = 300,
    cost = { energy = "100" },
    cast = { point = 20, period = 20, pays = "start", refund = "full" },
    effect = { relocate = {
        journey = { from_aim = {
            party = { around = {
                at = { kind = "ground", range = 9 }, area = 2, relations = "enemy",
                kinds = { tags = { "biological", "mechanical" } },
                sight = "seen", count = { at_most = 4 }, shortfall = "leave",
            } },
            to = "caster",
        } },
        landing = "anywhere",
    } },
})
-- The arbiter carries the veil: everything of its side's under it is
-- concealed, itself excepted, and the veil moves with it.
define_entity("arbiter", {
    race = "conclave",
    location = { domain = "air", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.3", turn_rate = 20, pivot_rate = 20, weight = 4,
        armor = 1,
        sight_range = 9,
        supply_cost = 3,
    },
    pools = { health = { maximum = 200 }, energy = { maximum = 200, regen = "0.5", initial = { share = "0.75" } } },
    dying = { time = 2 },
    tags = { "mechanical" },
    price = { gold = 200, wood = 150 },
    train_time = 120,
    selection = { priority = 5 },
    skills = { "recall", "drag_in" },
    field_sources = {
        { field = "veil", area = 4, growth = "instant", while_rising = "nothing", while_disabled = "nothing" },
    },
})

-- Domination: the binder takes an enemy's or a neutral's unit for its own
-- side at once, and whatever of the kind rides inside it, even past the
-- side's supply cap. Buildings are never taken.
define_skill("domination", {
    caster = "entity",
    cooldown = 0,
    cost = { energy = "150" },
    effect = { change_owner = {
        on = { kind = { "enemy", "neutral" }, only = { tags = { "biological", "mechanical" } }, range = 7 },
        scope = "target_with_passengers",
        supply = "uncapped",
    } },
})
-- The binder fights with nothing but its will: no weapon, a deep pool of
-- energy, and one cast that turns a foe into its own side's.
define_entity("binder", {
    race = "conclave",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.25", turn_rate = 30, pivot_rate = 30, weight = 3,
        sight_range = 9,
        supply_cost = 4,
        cargo_size = 2,
    },
    pools = { health = { maximum = 60 }, energy = { maximum = 200, regen = "0.5", initial = { share = "0.25" } } },
    dying = FALLS,
    tags = { "biological" },
    price = { gold = 150, wood = 150 },
    train_time = 100,
    selection = { priority = 10 },
    skills = { "domination" },
})
