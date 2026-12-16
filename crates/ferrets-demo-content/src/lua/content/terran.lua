-- Every Terran building goes up from a tenth of its health and gains the
-- rest with the work; what it takes while going up stays taken.
-- Every finished Terran building burns: under 34% of its health it bears
-- the fire, which drains three points a second at 20 Hz until an SCV
-- mends it back over the line or it burns down. A site going up does not
-- burn. The drain lands on `health_drain`, which a health pool carries
-- beside it.

-- The terrans' production buildings fly, and leave their annexes behind.
define_race("terran")

-- Smoke from a grenade hangs a level above the ground it covers: whoever
-- stands below its top sees its near edge and nothing behind it, whatever
-- side they are on; a flier looks down over it. Nothing sustains it, so it
-- thins ring by ring, two seconds a ring.
define_field("smoke", {
    terrains = "any",
    spreads_on = GROUND,
    decay = { cycle = 40 },
    blocks_sight = { height = 1, of = RELATIONS.EVERY },
})

define_entity_buff("on_fire", {
    lasting = { as_long_as = { all = { "risen", { health = { under_share = "0.34" } } } } },
    stack = "ignore",
    effects = { { stats = { { entity_stat = "health_drain", op = "flat", value = "0.15" } } } },
})
-- A command center going up stands in scaffolding, which hides half
-- of what it would see.
define_entity_buff("scaffolding", {
    lasting = { as_long_as = { unless = "risen" } },
    stack = "ignore",
    effects = { { stats = { { entity_stat = "sight_range", op = "percent", value = "-0.5" } } } },
})
-- The marine's field dressing: two points a second, ten seconds after the
-- last hit landed. Nothing else mends a marine.
define_entity_buff("combat_drugs", {
    lasting = { as_long_as = { unhurt_for = 200 } },
    stack = "ignore",
    effects = { { stats = { { entity_stat = "health_regen", op = "flat", value = "0.1" } } } },
})
-- A shot-up tank crawls until it is patched.
define_entity_buff("limping", {
    lasting = { as_long_as = { health = { under_share = "0.5" } } },
    stack = "ignore",
    effects = { { stats = { { entity_stat = "speed", op = "percent", value = "-0.3" } } } },
})
-- The race that takes its buildings with it. The command center, the
-- barracks and the factory lift off into the air layer and set down again
-- wherever the ground is clear, leaving whatever was docked beside them
-- behind — and an abandoned annex answers to whoever lands next to it.
--
-- The SCV attends each job in its own way: it sits on the site it raises,
-- stands next to the tree it cuts, crowds a repair with its fellows, and
-- disappears into a refinery to load up.
--
-- The scanner sweep: sight over a patch of map for nine seconds, cast at
-- any cell whether or not it can be seen, and outliving the station that
-- cast it. It leaves no field and no unit behind — only the watch itself.
define_skill("scanner_sweep", {
    caster = "entity",
    cooldown = 200,
    cost = { energy = "50" },
    effect = { watch = { at = "ground", area = 6, duration = 180, detection = GROUND | AIR } },
})

-- The wraith's cloak: a buff that conceals and nothing else, switched on
-- for a price and kept up from the pool every tick, so a wraith that lets
-- its energy run dry is seen again. Two hundred energy at a quarter a tick
-- net of regeneration is about a minute of cloak. Switching it off is
-- taking the buff back. Neither shooting nor casting ends it.
define_entity_buff("cloaked", {
    lasting = { upkeep = { cost = { energy = "0.25" }, period = 1 } },
    stack = "ignore",
    effects = { "conceal" },
})
define_skill("cloak", {
    caster = "entity",
    cooldown = 20,
    cost = { energy = "25" },
    effect = { apply_buff = { buff = "cloaked", on = "caster" } },
})
define_skill("decloak", {
    caster = "entity",
    cooldown = 0,
    effect = { remove_buff = { buff = "cloaked", on = "caster" } },
})

-- Siege mechanics, researched in the tech lab and unlocking nothing but
-- the tank's other form.
define_research("siege_tech", {
    price = { gold = 100, wood = 50 },
    time = 160,
})

-- One at a time to a job, and on the job itself while it builds: the SCV
-- takes the single berth of whatever it is raising, works a tree from the
-- next cell over, and crowds around a repair with every other SCV sent to
-- it.
define_entity("scv", {
    race = "terran",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.3", turn_rate = 30, pivot_rate = 30, weight = 1, sight_range = 4,
        repair_speed = "1.0", repair_cost_factor = "0.25", repair_range = 1,
        build_range = 1, harvest_range = 1,
        supply_cost = 1,
        cargo_size = 1,
    },
    pools = { health = { maximum = 40 } },
    dying = FALLS,
    price = { gold = 50 },
    train_time = 40,
    builder = {
        builds = { "command_center", "barracks", "factory", "supply_depot", "refinery", "missile_turret" },
        attendance = { attached = { berths = "rim", stance = { roaming = { speed = "0.08", dwell = 30 } } } },
    },
    repairer = {
        repairs = { tags = { "building", "mechanical" } },
        rate = { mode = "production" },
        presence = { present = { crew = "any" } },
        cost = { mode = "pro_rata" },
        patience = 200,
    },
    tags = { "biological" },
    -- Gold is worked from inside a refinery and nowhere else: one SCV at a
    -- time disappears into it, and a bare seam is not a source it may
    -- work. Wood is cut from the next cell over, one axe to a tree.
    resource_carrier = {
        gold = { capacity = 5, time = 20, presence = { hidden = { crew = 1 } }, sources = { types = { "refinery" } } },
        wood = { capacity = 5, time = 20, presence = { present = { crew = 1 } } },
    },
})

-- The repair drone: a machine that mends and does nothing else. Unlike the
-- SCV it ignores what the job took to build, patching 5 health a tick
-- whatever it works on, and it bills a gold for every tick it works rather
-- than a share of the price: quick and pricey on a cheap wall, a bargain on
-- an expensive one. It joins an SCV crew on a repair, and lasts a minute.
define_entity("repair_drone", {
    race = "terran",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.3", turn_rate = 30, pivot_rate = 30, weight = 1, sight_range = 4,
        repair_speed = "1.0", repair_range = 1,
        lifetime = 1200,
    },
    pools = { health = { maximum = 60 } },
    dying = { time = 2 },
    tags = { "mechanical" },
    repairer = {
        repairs = { tags = { "building", "mechanical" } },
        rate = { mode = "per_tick", health = "5.0" },
        presence = { present = { crew = "any" } },
        cost = { mode = "per_tick", resources = { gold = 1 } },
        -- A machine that mends machines patches itself up too, at the same
        -- 5 a tick and the same gold a tick.
        self_repair = true,
        -- Broke for ten seconds and the job is abandoned, as an SCV's is.
        patience = 200,
    },
})

-- The flying structures are pairs, as the elves' ancients are: the
-- grounded form works, the airborne one only flies. Liftoff revalidates
-- (nothing contests the sky) and landing reserves the ground it is coming
-- down on, so the spot cannot be built over mid-descent.
local LIFTS = { time = 40, placement = "revalidate", cancel = "committed" }
local LANDS = { time = 40, placement = "reserve", cancel = "committed" }

define_entity("command_center", {
    race = "terran",
    location = { domain = "land", size = { 3, 3 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 9, supply_provided = 10, build_range = 1 },
    pools = { health = { maximum = 800 } },
    dying = { time = 2 },
    price = { gold = 400 },
    rise = { time = 200, pools = { health = { follows_work_from = { share = "0.1" } } } },
    trainer = { trains = { "scv" } },
    resource_storage = { "gold", "wood" },
    -- It raises its own annex, standing where it stands while the work is
    -- done: the dock is the next cell over, so there is nowhere to walk.
    builder = { builds = { "comsat_station" }, attendance = { present = { crew = 1 } } },
    docks = { { at = { 3, 0 }, accepts = { types = { "comsat_station" } } } },
    berths = { rim = { points = rim(3, 3), slots = 1 } },
    tags = { "building" },
    passives = { "on_fire", "scaffolding" },
    morphs = {
        { into = "command_center_aloft", land_pool_carry = { health = "clamp" }, time = LIFTS.time, placement = LIFTS.placement, cancel = LIFTS.cancel },
    },
})
-- Aloft it trains nothing, stores nothing, docks nothing and defends
-- itself with nothing: a building in transit, and the easiest target on
-- the map.
define_entity("command_center_aloft", {
    race = "terran",
    location = { domain = "air", size = { 3, 3 }, solidity = "solid", occupancy = { claim = { radius = "1.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.12", turn_rate = 6, pivot_rate = 6, pivot_angle = 90, weight = 12, sight_range = 9, supply_provided = 10,
    },
    pools = { health = { maximum = 800 } },
    dying = { time = 2 },
    -- Nothing builds or trains this form, so it carries the price and
    -- pace of the one it changes from: what an SCV mends it against.
    price = { gold = 400 },
    train_time = 200,
    tags = { "building" },
    passives = { "on_fire" },
    selection = { priority = 6 },
    morphs = {
        { into = "command_center", land_pool_carry = { health = "clamp" }, time = LANDS.time, placement = LANDS.placement, cancel = LANDS.cancel },
    },
})

-- Infantry come from a hall of their own. It flies like the other two, but
-- it offers no dock, so it leaves nothing behind when it goes.
define_entity("barracks", {
    race = "terran",
    location = { domain = "land", size = { 3, 3 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 6 },
    pools = { health = { maximum = 500 } },
    dying = { time = 2 },
    price = { gold = 150 },
    rise = { time = 100, pools = { health = { follows_work_from = { share = "0.1" } } } },
    repair_ratio = "0.5",
    trainer = { trains = { "marine" } },
    berths = { rim = { points = rim(3, 3), slots = 1 } },
    tags = { "building" },
    passives = { "on_fire" },
    morphs = {
        { into = "barracks_aloft", land_pool_carry = { health = "clamp" }, time = LIFTS.time, placement = LIFTS.placement, cancel = LIFTS.cancel },
    },
})
define_entity("barracks_aloft", {
    race = "terran",
    location = { domain = "air", size = { 3, 3 }, solidity = "solid", occupancy = { claim = { radius = "1.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.15", turn_rate = 6, pivot_rate = 6, pivot_angle = 90, weight = 10, sight_range = 6,
    },
    pools = { health = { maximum = 500 } },
    dying = { time = 2 },
    -- Nothing builds or trains this form, so it carries the price and
    -- pace of the one it changes from: what an SCV mends it against.
    price = { gold = 150 },
    train_time = 100,
    tags = { "building" },
    passives = { "on_fire" },
    selection = { priority = 6 },
    morphs = {
        { into = "barracks", land_pool_carry = { health = "clamp" }, time = LANDS.time, placement = LANDS.placement, cancel = LANDS.cancel },
    },
})

define_entity("factory", {
    race = "terran",
    location = { domain = "land", size = { 3, 3 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 6, build_range = 1 },
    pools = { health = { maximum = 500 } },
    dying = { time = 2 },
    price = { gold = 200, wood = 100 },
    rise = { time = 120, pools = { health = { follows_work_from = { share = "0.1" } } } },
    repair_ratio = "0.5",
    trainer = { trains = { "tank", "wraith" } },
    builder = { builds = { "tech_lab" }, attendance = { present = { crew = 1 } } },
    docks = { { at = { 3, 0 }, accepts = { types = { "tech_lab" } } } },
    berths = { rim = { points = rim(3, 3), slots = 1 } },
    tags = { "building" },
    passives = { "on_fire" },
    morphs = {
        { into = "factory_aloft", land_pool_carry = { health = "clamp" }, time = LIFTS.time, placement = LIFTS.placement, cancel = LIFTS.cancel },
    },
})
define_entity("factory_aloft", {
    race = "terran",
    location = { domain = "air", size = { 3, 3 }, solidity = "solid", occupancy = { claim = { radius = "1.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.15", turn_rate = 6, pivot_rate = 6, pivot_angle = 90, weight = 10, sight_range = 6,
    },
    pools = { health = { maximum = 500 } },
    dying = { time = 2 },
    -- Nothing builds or trains this form, so it carries the price and
    -- pace of the one it changes from: what an SCV mends it against.
    price = { gold = 200, wood = 100 },
    train_time = 120,
    tags = { "building" },
    passives = { "on_fire" },
    selection = { priority = 6 },
    morphs = {
        { into = "factory", land_pool_carry = { health = "clamp" }, time = LANDS.time, placement = LANDS.placement, cancel = LANDS.cancel },
    },
})

-- The drone call: a repair drone dropped beside a cell the side can see,
-- paid out of the station's energy like the sweep. It lands working and
-- winds down on its own a minute later.
define_skill("call_drone", {
    caster = "entity",
    cooldown = 200,
    cost = { energy = "50" },
    effect = { summon = {
        at = { kind = "ground" },
        entity = "repair_drone",
        count = 1,
        placement = "nearby",
        landing = "sighted",
        arrives = "standing",
    } },
})

-- The comsat station: an annex with a pool of its own, and the only
-- building in the demo that casts. Without a command center beside it it
-- stands switched off, waiting; land any player's command center next to
-- it and it is theirs.
define_entity("comsat_station", {
    race = "terran",
    location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 6,
    },
    pools = {
        health = { maximum = 250 },
        -- Two hundred to a pool that refills slowly: four sweeps held in
        -- reserve, and a wait between them. The site has none; the
        -- finished station starts at a quarter.
        energy = { maximum = 200, regen = "0.2", initial = { share = "0.25" } },
    },
    dying = { time = 2 },
    price = { gold = 50, wood = 50 },
    rise = { time = 80, pools = { health = { follows_work_from = { share = "0.1" } }, energy = "gained_on_risen" } },
    skills = { "scanner_sweep", "call_drone" },
    tags = { "building" },
    passives = { "on_fire" },
    annex = { alone = { work = "idles", life = "endures" }, claim = "seized" },
})

-- The wraith: a fighter that flies, shoots at anything, and hides in
-- plain sight for as long as its energy holds.
define_entity("wraith", {
    race = "terran",
    location = { domain = "air", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.45", turn_rate = 30, pivot_rate = 30, weight = 3,
        damage = 8, attack_range = 5, acquire_range = 7, attack_period = 12, damage_point = 4,
        sight_range = 9,
        supply_cost = 2,
    },
    pools = { health = { maximum = 120 }, energy = { maximum = 200, regen = "0.1", initial = { share = "0.25" } } },
    dying = { time = 2 },
    tags = { "mechanical" },
    attack = { targets = GROUND | AIR },
    price = { gold = 150, wood = 100 },
    train_time = 90,
    skills = { "cloak", "decloak" },
    selection = { priority = 10 },
})

-- The turret's rack: a gun that bears on its own, the way a tower aims
-- without turning its walls, and reaches only the air. Its missiles burst
-- in the air a cell around the hit, sparing its own side: the burst finds
-- whatever can be attacked there — a flier, a grounded gryphon or a tower
-- tall enough to be shot out of the sky — and leaves the ground beneath
-- alone.
define_turret("missile_rack", {
    targets = AIR,
    projectile = "arrow",
    splash = {
        shape = "circular",
        core = { area = 1, fraction = "0.5" },
        rings = {},
        layers = AIR,
        friendly_fire = false,
    },
})
-- The missile turret: the terran answer to what flies and to what hides.
-- It shoots into the air alone, and detects a little short of where it
-- sees.
define_entity("missile_turret", {
    race = "terran",
    location = { domain = "land", size = 1, solidity = "solid", occupancy = "static" },
    stats = { armor = 1,
        damage = 12, attack_range = 7, acquire_range = 8, attack_period = 15, damage_point = 5,
        sight_range = 9,
    },
    pools = { health = { maximum = 200 } },
    dying = { time = 2 },
    price = { gold = 75, wood = 25 },
    rise = { time = 60, pools = { health = { follows_work_from = { share = "0.1" } } } },
    berths = { rim = { points = rim(1, 1), slots = 1 } },
    tags = { "building" },
    passives = { "on_fire" },
    turrets = {
        { turret = "missile_rack" },
    },
    field_sources = {
        { field = "true_sight", area = 7, growth = "instant", while_rising = "nothing", while_disabled = "nothing" },
    },
})

-- The tech lab: the annex that researches. It keeps its footing without a
-- primary — a lab is a lab — but does nothing at all until a factory
-- stands beside it again.
define_entity("tech_lab", {
    race = "terran",
    location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 5 },
    pools = { health = { maximum = 300 } },
    dying = { time = 2 },
    price = { gold = 50, wood = 25 },
    rise = { time = 80, pools = { health = { follows_work_from = { share = "0.1" } } } },
    researcher = { "siege_tech" },
    tags = { "building" },
    passives = { "on_fire" },
    annex = { alone = { work = "idles", life = "endures" }, claim = "seized" },
})

-- A supply depot lowers into the ground in half a second and is walked
-- over by every side; raising it again asks idle own and allied units off
-- and is refused while an enemy, a busy unit or one holding its ground
-- stands on it. It keeps its supply either way.
define_entity("supply_depot", {
    race = "terran",
    location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 3, supply_provided = 6 },
    pools = { health = { maximum = 200 } },
    dying = { time = 2 },
    price = { gold = 40, wood = 20 },
    rise = { time = 60, pools = { health = { follows_work_from = { share = "0.1" } } } },
    tags = { "building" },
    passives = { "on_fire" },
    berths = { rim = { points = rim(2, 2), slots = 1 } },
    morphs = {
        { into = "supply_depot_lowered", land_pool_carry = { health = "clamp" },
          time = 10, placement = "revalidate", cancel = "committed" },
    },
})
define_entity("supply_depot_lowered", {
    race = "terran",
    location = { domain = "land", size = { 2, 2 }, solidity = "underfoot", occupancy = "static" },
    stats = { sight_range = 3, supply_provided = 6 },
    pools = { health = { maximum = 200 } },
    dying = { time = 2 },
    -- Nothing builds or trains this form, so it carries the price and
    -- pace of the one it changes from: what an SCV mends it against.
    price = { gold = 40, wood = 20 },
    train_time = 60,
    tags = { "building" },
    passives = { "on_fire" },
    berths = { rim = { points = rim(2, 2), slots = 1 } },
    morphs = {
        { into = "supply_depot", land_pool_carry = { health = "clamp" },
          time = 10, placement = "reserve", cancel = "committed" },
    },
})

-- Raised over a gold mine and mined in its place: an SCV walks inside and
-- comes out loaded, and the mine is handed back with whatever is left if
-- the refinery falls.
define_entity("refinery", {
    race = "terran",
    location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 4 },
    pools = { health = { maximum = 500 } },
    dying = { time = 2 },
    price = { gold = 75 },
    rise = { time = 90, pools = { health = { follows_work_from = { share = "0.1" } } } },
    tags = { "building" },
    passives = { "on_fire" },
    resource_source = { kind = "gold", depletion = "persist" },
    overbuilds = "gold_mine",
    -- The `rim` is where an SCV stands to *raise* it. Working the gold
    -- needs no seat: the SCV goes inside, and it is the only gold source
    -- an SCV may work at all.
    berths = { rim = { points = rim(2, 2), slots = 1 } },
})

-- The marine's smoke grenade: thrown at any cell, seen or not, it smokes
-- the cells three around it. It costs nothing but the twenty
-- seconds until the next.
define_skill("smoke_grenade", {
    caster = "entity",
    cooldown = 400,
    effect = { field = { at = "ground", field = "smoke", area = 3, action = "cover" } },
})
define_entity("marine", {
    race = "terran",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.3", turn_rate = 30, pivot_rate = 30, weight = 2,
        damage = 6, attack_range = 4, acquire_range = 7, attack_period = 8, damage_point = 3,
        sight_range = 8,
        supply_cost = 1,
        cargo_size = 1,
    },
    pools = { health = { maximum = 45 } },
    dying = FALLS,
    tags = { "biological" },
    -- A rifle: the shot lands the tick it is fired, with nothing to
    -- outrun and nothing to dodge.
    attack = { targets = GROUND | AIR },
    price = { gold = 60 },
    train_time = 45,
    skills = { "smoke_grenade" },
    passives = { "combat_drugs" },
})

-- The tank: the demo's other 2x2 gun, and the counterpart to the orc
-- war wagon. The wagon carries a turret, so its gun bears while the hull
-- keeps its heading; the tank's gun is the hull's own, in an arc of twenty
-- degrees, so it must come about to answer anything — and a tank caught
-- broadside holds its fire until it has.
--
-- Sieged it plants itself: it gives up its engine for twice the reach and
-- twice the shell, and the change is the ancients' rooting — reserving the
-- ground going down, revalidating it coming back up. A factory builds one
-- with a tech lab docked, or without once siege mechanics are known, and
-- only siege mechanics let it dig in.
local function tank(name, extra)
    local def = {
        race = "terran",
        location = { domain = "ground", size = { 2, 2 }, solidity = "solid", occupancy = { claim = { radius = "1" } } },
        dying = { time = 2 },
        tags = { "mechanical" },
        selection = { priority = 10 },
    }
    for key, value in pairs(extra) do def[key] = value end
    define_entity(name, def)
end
tank("tank", {
    movement = MOVER,
    stats = {
        speed = "0.18", turn_rate = 9, pivot_rate = 12, pivot_angle = 90,
        weight = 6, armor = 1, sight_range = 9,
        damage = 20, attack_range = 6, acquire_range = 8, attack_period = 26, damage_point = 10,
        -- The gun is the hull: it comes about at the hull's own pace, and
        -- fires only through a narrow arc ahead of it.
        attack_arc = 20,
        supply_cost = 2,
    },
    pools = { health = { maximum = 160 } },
    -- The gun leaves what it kills: only the planted form shells a body
    -- to nothing, which is what makes planting the answer to raised dead.
    attack = { targets = GROUND },
    price = { gold = 150, wood = 100 },
    train_time = 100,
    -- A factory builds tanks with a tech lab docked, and keeps building
    -- them without one once siege mechanics are known.
    requires = { any = { { annexed = "tech_lab" }, { research = "siege_tech" } } },
    passives = { "limping" },
    morphs = {
        { into = "siege_tank", land_pool_carry = { health = "clamp" }, time = 60, placement = "reserve", cancel = "committed",
          requires = { { research = "siege_tech" } } },
    },
})

-- Sieged, the tank holds still where it stands: a body with no
-- movement, fixed in contact; others walk around it and never push it.
tank("siege_tank", {
    stats = { armor = 1, sight_range = 11,
        -- Planted, the gun traverses: no arc, so it answers whatever comes
        -- into its reach from any side.
        -- Its reach outruns its eyes on purpose: planted, it shells
        -- ground it cannot see, and wants something of its own out front
        -- to spot for it.
        damage = 40, attack_range = 12, acquire_range = 13, attack_period = 40, damage_point = 16,
        supply_cost = 2,
    },
    pools = { health = { maximum = 160 } },
    attack = {
        targets = GROUND,
        slain = "nothing",
        -- A ring of blast around the hit: half of it one cell out, a
        -- quarter two, and it does not spare its own.
        splash = {
            shape = "circular",
            core = { area = 1, fraction = "0.5" },
            rings = { { width = 1, fraction = "0.25" } },
            layers = GROUND,
            friendly_fire = true,
        },
    },
    -- Nothing builds or trains a planted tank, so it carries what the
    -- player paid to have one standing: the tank's price, and the pace of
    -- the training and the digging in together. That is what an SCV mends
    -- it against.
    price = { gold = 150, wood = 100 },
    train_time = 160,
    morphs = {
        { into = "tank", land_pool_carry = { health = "clamp" }, time = 60, placement = "revalidate", cancel = "committed" },
    },
})
