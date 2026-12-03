-- The race that makes use of what the others leave behind. Its ground is
-- blight, spread by every structure it raises and needed by all but the
-- hall and the mine; its gold comes from a mine raised over the seam with
-- five acolytes seated round it, banking where they stand; its wood is cut
-- by the ghoul, which fights when it is not carrying; its supply comes from
-- ziggurats that harden into towers; and its necromancers raise skeletons
-- out of corpses — anyone's — that stand for forty-five seconds and then
-- fall apart.

-- The undead raise their buildings on blight and their soldiers from the
-- bodies everyone else leaves.
define_race("undead")

-- Blight is the ground the undead build on: it spreads from every
-- structure they raise, heals what stands on it, and stays once nothing
-- sustains it, outliving the structure that spread it. Unlike creep it
-- watches nothing — the dead see by their own eyes.
define_field("blight", { terrains = LAND, spreads_on = GROUND, decay = "never" })

-- What a structure that will not stand on blight declares.
local NOT_ON_BLIGHT = { forbids = "blight" }

-- Marks an undead hall grown past the necropolis. What the temple asks
-- for is the tier, not one form of it: a hall grown all the way to the
-- citadel answers for it as the halls of the dead do.
define_tag("grown_hall")

-- Every undead structure stands on blight and spreads its own, so a base
-- grows its ground outward as it is built. The hall and the mine are the
-- exceptions: they make blight where there is none.
local ON_BLIGHT = { requires = "blight", of = RELATIONS.EVERY, coverage = "every" }
local function blights(area)
    return { { field = "blight", area = area, growth = "instant", while_rising = "nothing", while_disabled = "full" } }
end
-- The dead mend only on their own ground: off blight nothing knits.
local MENDS = { stats = { { entity_stat = "health_regen", op = "flat", value = "0.1" } } }
local HEALS_ON_BLIGHT = { field = "blight", of = RELATIONS.EVERY, coverage = "any", inside = { MENDS } }
-- A necromancer mends on the blight and, away from it, holds half its
-- energy ceiling, and what it holds stays where it was — clamped, never
-- given back: stepping back onto the blight lifts the ceiling and nothing
-- else. One entry says both sides.
local BOUND_TO_BLIGHT = { field = "blight", of = RELATIONS.EVERY, coverage = "any",
    inside = { MENDS },
    outside = { {
        pool_maximums = { { entity_stat = "max_energy", op = "percent", value = "-0.5" } },
        pool_shift = "clamp",
    } } }
define_entity("acolyte", {
    race = "undead",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.3", turn_rate = 30, pivot_rate = 30, weight = 1, sight_range = 4,
        build_range = 1, harvest_range = 1,
        supply_cost = 1,
        cargo_size = 1,
    },
    pools = { health = { maximum = 40 } },
    dying = FALLS,
    price = { gold = 50 },
    train_time = 40,
    -- It summons a structure and walks away; the site finishes on its own.
    builder = {
        builds = { "necropolis", "haunted_mine", "ziggurat", "crypt", "graveyard", "temple_of_the_damned" },
        attendance = "unattended",
    },
    tags = { "biological" },
    field_effects = { HEALS_ON_BLIGHT },
    -- Ten gold every five seconds, straight to the stockpile, from the rim
    -- of a haunted mine and nowhere else: a bare seam seats nobody.
    resource_carrier = {
        gold = {
            capacity = 10, time = 100, banking = "direct",
            sources = { types = { "haunted_mine" } },
            presence = { attached = { berths = "crypt", stance = "still" } },
        },
    },
})

define_entity("ghoul", {
    race = "undead",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.35", turn_rate = 30, pivot_rate = 30, weight = 2,
        damage = 8, attack_range = 1, acquire_range = 6, attack_period = 8, damage_point = 4,
        sight_range = 6, harvest_range = 1,
        supply_cost = 1,
        cargo_size = 1,
    },
    pools = { health = { maximum = 60 } },
    dying = FALLS,
    price = { gold = 80 },
    train_time = 50,
    tags = { "biological" },
    attack = { targets = GROUND },
    field_effects = { HEALS_ON_BLIGHT },
    -- A ghoul carrying wood is a ghoul not fighting: a running order is
    -- what keeps it out of a fight it did not pick.
    resource_carrier = {
        wood = { capacity = 20, time = 20, presence = { present = { crew = 1 } } },
    },
})

-- What comes out of a body: free, costing no supply, standing forty-five
-- seconds unless the research lengthens it, and leaving nothing when it
-- falls apart.
define_entity("skeleton", {
    race = "undead",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.3", turn_rate = 30, pivot_rate = 30, weight = 2,
        damage = 7, attack_range = 1, acquire_range = 6, attack_period = 14, damage_point = 6,
        sight_range = 5,
        lifetime = 900,
        cargo_size = 1,
    },
    pools = { health = { maximum = 50 } },
    dying = { time = 2 },
    attack = { targets = GROUND },
    field_effects = { HEALS_ON_BLIGHT },
})

-- The reach is the skill's own, as its price is: told to raise a body
-- across the field, a necromancer walks to six cells of it and then casts.
-- Raising the dead is not instant: the necromancer works at it for a
-- second, and is another half-second putting his arms down. Cut the order
-- short before the bodies rise and the energy is not spent.
define_skill("raise_dead", {
    caster = "entity",
    cooldown = 160,
    cost = { energy = "40" },
    cast = { point = 30, period = 45, pays = "landing" },
    -- Bodies, and bodies only: the filter names what it raises from rather
    -- than taking whatever the field happens to leave lying.
    effect = { summon = {
        at = { kind = "fallen", only = { types = { "corpse" } }, range = 6 },
        entity = "skeleton",
        count = 2,
        placement = "nearby",
        landing = "anywhere",
        arrives = "standing",
    } },
})
define_player_buff("skeletal_longevity", {
    stack = "ignore",
    entity_modifiers = { { stats = { { entity_stat = "lifetime", op = "flat", value = "300" } } } },
})
define_research("skeletal_longevity", {
    price = { gold = 100 },
    time = 200,
    buff = "skeletal_longevity",
})

-- The grave gate: the necromancer and up to two dozen of his side's
-- units around him — acolytes, ghouls and skeletons, never a building —
-- step out at one of his halls, after a long incantation; if they would
-- not all fit there, the gate does not open.
define_skill("grave_gate", {
    caster = "entity",
    cooldown = 600,
    cost = { energy = "100" },
    cast = { point = 100, period = 100, pays = "start", refund = "none" },
    effect = { relocate = {
        journey = { from_caster = {
            party = { caster_and_around = {
                area = 4, relations = "own",
                kinds = { types = { "acolyte", "ghoul", "skeleton" } },
                sight = "seen", count = { at_most = 24 }, shortfall = "refuse",
            } },
            to = { aim = { kind = "own", only = { types = { "necropolis", "halls_of_the_dead", "black_citadel" } } } },
        } },
        landing = "anywhere",
    } },
})
-- Homeward: the necromancer alone steps out at whichever of his
-- halls is nearest, wherever he stands.
define_skill("homeward", {
    caster = "entity",
    cooldown = 900,
    cast = { point = 60, period = 60, pays = "start", refund = "none" },
    effect = { relocate = {
        journey = { from_caster = {
            party = "caster",
            to = { home = { types = { "necropolis", "halls_of_the_dead", "black_citadel" } } },
        } },
        landing = "anywhere",
    } },
})

-- Unhurt, the necromancer's mana comes quicker; once wounded, only blight
-- brings him back to it.
define_entity_buff("composed", {
    lasting = { as_long_as = { health = { at_least_share = 1 } } },
    stack = "ignore",
    effects = { { stats = { { entity_stat = "energy_regen", op = "flat", value = "0.2" } } } },
})
define_entity("necromancer", {
    race = "undead",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.28", turn_rate = 30, pivot_rate = 30, weight = 2,
        damage = 5, attack_range = 4, acquire_range = 6, attack_period = 20, damage_point = 8,
        sight_range = 8,
        supply_cost = 2,
        cargo_size = 1,
    },
    pools = { health = { maximum = 45 }, energy = { maximum = 100, regen = "0.3", initial = { share = "0.25" } } },
    dying = FALLS,
    price = { gold = 100 },
    train_time = 60,
    tags = { "biological" },
    attack = { targets = GROUND, projectile = "arrow" },
    skills = { "raise_dead", "grave_gate", "homeward" },
    passives = { "composed" },
    field_effects = { BOUND_TO_BLIGHT },
})

-- The hall, in three forms. Each grows into the next through an interim
-- form that trains nothing, so the hall is silent while it rises; a change
-- ordered with acolytes queued is refused until the queue is empty.
local function hall(name, into, health, stats, extra)
    local pools = { health = { maximum = health } }
    local def = {
        race = "undead",
        location = { domain = "land", size = { 3, 3 }, solidity = "solid", occupancy = "static" },
        stats = stats,
        pools = pools,
        dying = { time = 2 },
        tags = { "building" },
        trainer = { trains = { "acolyte" } },
        resource_storage = { "wood" },
        field_sources = blights(6),
    }
    for key, value in pairs(extra or {}) do def[key] = value end
    if into then
        local rising = into .. "_rising"
        def.morphs = { { into = into, land_pool_carry = { health = "share" },
                         via = { form = rising, enter_pool_carry = { health = "share" }, interrupted = { reverts = { health = "restore" } } },
                         time = 120, placement = "revalidate", cancel = "refundable",
                         cost = { resources = { gold = 150 } } } }
        -- The hall rising is still the place wood is carried to, so a
        -- ghoul with a load does not wait out the change. It wears the
        -- tags of the hall it grew from, so a tier already reached stays
        -- reached while the next one rises, and a tier is reached when
        -- its growth finishes rather than when it starts.
        define_entity(rising, {
            race = "undead",
            location = { domain = "land", size = { 3, 3 }, solidity = "solid", occupancy = "static" },
            stats = stats,
            pools = pools,
            dying = { time = 2 },
            tags = def.tags,
            resource_storage = { "wood" },
            field_sources = blights(6),
        })
    end
    define_entity(name, def)
end
hall("necropolis", "halls_of_the_dead", 700,
    { sight_range = 9, supply_provided = 10 },
    { cost = { gold = 350 }, rise = { time = 180, pools = { health = "initial" } } })
-- A grown hall is never built, so it carries the necropolis's price and
-- every growth paid since, over the raising and the growing together.
hall("halls_of_the_dead", "black_citadel", 900,
    { sight_range = 10, supply_provided = 10 },
    { tags = { "building", "grown_hall" },
      price = { gold = 500 }, rise = { time = 300, pools = { health = "initial" } } })
-- The citadel is the one hall that answers for itself: bolts at whatever
-- comes into its reach, in the air as readily as on the ground.
hall("black_citadel", nil, 1100,
    { sight_range = 11, supply_provided = 10,
      damage = 18, attack_range = 8, acquire_range = 9, attack_period = 22, damage_point = 9 },
    { tags = { "building", "grown_hall" },
      price = { gold = 650 }, rise = { time = 420, pools = { health = "initial" } },
      attack = { targets = GROUND | AIR, projectile = "arrow" } })

-- Raised over a gold seam, the haunted mine is the mine from then on: it
-- takes the gold that was left, seats five acolytes round its rim, and
-- gives the seam back with whatever remains if it is torn down. A mine is
-- where the gold is, so it needs no blight — and makes its own.
define_entity("haunted_mine", {
    race = "undead",
    location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 6 },
    pools = { health = { maximum = 600 } },
    dying = { time = 2 },
    price = { gold = 100 },
    rise = { time = 100, pools = { health = "initial" } },
    tags = { "building" },
    resource_source = { kind = "gold", depletion = "destroy" },
    overbuilds = "gold_mine",
    -- Five spots in a star about the mine's middle, two on its own ground
    -- and three a half-cell outside it, so five acolytes at work stand
    -- the points of one.
    berths = { crypt = { points = {
        { "1.0", "2.2" }, { "-0.1", "1.4" }, { "0.3", "0.0" }, { "1.7", "0.0" }, { "2.1", "1.4" },
    }, slots = 5 } },
    field_sources = blights(4),
})

-- Supply that hardens: a ziggurat feeds ten, and for a hundred gold it
-- becomes a tower that still feeds ten and shoots. The spirit tower
-- answers everything; the nerubian one is the heavier gun, and flat.
define_entity("ziggurat", {
    race = "undead",
    location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 6, supply_provided = 10 },
    pools = { health = { maximum = 300 } },
    dying = { time = 2 },
    price = { gold = 80, wood = 30 },
    rise = { time = 100, pools = { health = "initial" } },
    tags = { "building" },
    field_placement = { ON_BLIGHT },
    field_sources = blights(4),
    morphs = {
        { into = "spirit_tower", land_pool_carry = { health = "share" }, time = 70, placement = "revalidate", cancel = "refundable",
          cost = { resources = { gold = 100 } },
          requires = { { entity_type = "graveyard" } } },
        { into = "nerubian_tower", land_pool_carry = { health = "share" }, time = 70, placement = "revalidate", cancel = "refundable",
          cost = { resources = { gold = 120, wood = 40 } },
          requires = { { entity_type = "graveyard" } } },
    },
})
-- A tower is only ever reached by hardening a ziggurat, so it carries the
-- ziggurat's price and the hardening's on top of it, over the raising and
-- the hardening together.
local function tower(name, health, stats, attack, price, rise_time, field_sources)
    define_entity(name, {
        race = "undead",
        location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
        stats = stats,
        pools = { health = { maximum = health } },
        dying = { time = 2 },
        tags = { "building" },
        attack = attack,
        price = price,
        rise = { time = rise_time, pools = { health = "initial" } },
        field_placement = { ON_BLIGHT },
        field_sources = field_sources,
    })
end
-- The spirit tower spreads blight and sees through cloaks: the undead's
-- one detector, as the ghostly eye it is.
tower("spirit_tower", 400,
    { sight_range = 8, supply_provided = 10,
      damage = 14, attack_range = 7, acquire_range = 8, attack_period = 18, damage_point = 7 },
    { targets = GROUND | AIR, projectile = "arrow" },
    { gold = 180, wood = 30 }, 170,
    { { field = "blight", area = 4, growth = "instant", while_rising = "nothing", while_disabled = "full" },
      { field = "true_sight", area = 7, growth = "instant", while_rising = "nothing", while_disabled = "nothing" } })
tower("nerubian_tower", 500,
    { sight_range = 8, supply_provided = 10,
      damage = 22, attack_range = 6, acquire_range = 7, attack_period = 24, damage_point = 10 },
    { targets = GROUND, projectile = "cannonball" },
    { gold = 200, wood = 70 }, 170,
    blights(4))

define_entity("crypt", {
    race = "undead",
    location = { domain = "land", size = { 3, 3 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 6 },
    pools = { health = { maximum = 500 } },
    dying = { time = 2 },
    price = { gold = 200, wood = 50 },
    rise = { time = 120, pools = { health = "initial" } },
    tags = { "building" },
    trainer = { trains = { "ghoul" } },
    field_placement = { ON_BLIGHT },
    field_sources = blights(4),
})

-- The graveyard unlocks the towers, and nothing else: the bodies it is
-- named for come from the field.
define_entity("graveyard", {
    race = "undead",
    location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 5 },
    pools = { health = { maximum = 300 } },
    dying = { time = 2 },
    price = { gold = 120, wood = 40 },
    rise = { time = 90, pools = { health = "initial" } },
    tags = { "building" },
    field_placement = { ON_BLIGHT },
    field_sources = blights(4),
})

define_entity("temple_of_the_damned", {
    race = "undead",
    location = { domain = "land", size = { 3, 3 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 6 },
    pools = { health = { maximum = 450 } },
    dying = { time = 2 },
    price = { gold = 250, wood = 100 },
    rise = { time = 140, pools = { health = "initial" } },
    tags = { "building" },
    trainer = { trains = { "necromancer" } },
    researcher = { "skeletal_longevity" },
    requires = { { tag = "grown_hall" } },
    field_placement = { ON_BLIGHT },
    field_sources = blights(4),
})
