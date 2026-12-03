define_race("orc")

-- A fog cloud a shaman calls down: its side sees every cell of it, while
-- an enemy, on the ground or in the air, sees nothing through it. It
-- lifts ring by ring, three seconds a ring.
define_field("fog_cloud", {
    terrains = "any",
    spreads_on = GROUND | AIR,
    decay = { cycle = 60 },
    watches = { of = RELATIONS.FRIENDLY },
    blocks_sight = { height = 2, of = "enemy" },
})

-- The frenzy ritual, a research that completes into a permanent player
-- buff, quickens every orc attack; researched at the war camp once a pig
-- farm stands.
define_player_buff("frenzy_ritual", {
    stack = "ignore",
    entity_modifiers = { {
        stats = { { entity_stat = "attack_period", op = "percent", value = "-0.25" } },
    } },
})
define_research("frenzy_ritual", {
    price = { gold = 150 },
    time = 240,
    buff = "frenzy_ritual",
    requires = { { entity_type = "pig_farm" } },
})

-- Blood rite is the grunt's self-buff — the archer's frenzy at a different
-- price, health and gold instead of energy, so the cost arms can be
-- compared side by side. Second wind is the shaman's targeted mend: it
-- takes an allied unit, so its button arms a target click.
-- The shaman mends the living and nothing else: a filter on the aim, in
-- the same vocabulary a transporter says whom it carries.
define_skill("second_wind", {
    caster = "entity",
    cooldown = 120,
    cost = { energy = "20" },
    effect = { heal = { amount = "15", on = { kind = RELATIONS.FRIENDLY, only = { tags = { "biological" } } } } },
})
-- The shaman's curse withers an enemy's body for ten seconds: its health
-- ceiling falls by nearly a third, and a unit at half health stays at half
-- of the lowered ceiling — and back at half of its own when it ends.
define_entity_buff("withering", {
    lasting = { ticks = 200 },
    stack = "refresh",
    effects = { {
        pool_maximums = { { entity_stat = "max_health", op = "percent", value = "-0.3" } },
        pool_shift = "share",
    } },
})
define_skill("withering", {
    caster = "entity",
    cooldown = 200,
    cost = { energy = "25" },
    effect = { apply_buff = { buff = "withering", on = "enemy" } },
})
-- Blood rite unlocks with the frenzy ritual: the button sits grayed on
-- every grunt until the war camp finishes the research.
define_skill("blood_rite", {
    caster = "entity",
    cooldown = 160,
    cost = { health = "8", resources = { gold = 10 } },
    effect = { apply_buff = { buff = "frenzy", on = "caster" } },
    requires = { { research = "frenzy_ritual" } },
})

-- The orc air transport: a 2x2 flier, and the demo's first mover wider than
-- one cell. Its body is a circle of radius one, the circle inscribed in its
-- footprint, so it only routes through two-wide gaps.
define_entity("zeppelin", {
    race = "orc",
    location = { domain = "air", size = { 2, 2 }, solidity = "solid", occupancy = { claim = { radius = "1" } } },
    movement = MOVER,
    stats = {
        -- A gas envelope the size of a building: the heaviest thing that
        -- flies, so a gryphon meeting one aloft is the one that gives way.
        speed = "0.35", turn_rate = 6, pivot_rate = 9, pivot_angle = 90, weight = 8, sight_range = 10,
        supply_cost = 2,
        cargo_capacity = 4,
        -- A gangplank: one body a second each way, as the pig farm's is.
        load_range = 1, unload_range = 1,
        load_period = 20, unload_period = 20,
    },
    pools = { health = { maximum = 150 } },
    dying = { time = 2 },
    price = { gold = 160, wood = 60 },
    train_time = 90,
    -- Carries the workforce and the army alike — and whoever is aboard
    -- when it is shot down goes down with it, the same bargain the
    -- gryphon's rider strikes aloft.
    transporter = {
        carries = { types = { "peon", "grunt", "shaman" } },
        boarding = "own",
        fate = "destroy",
        conduct = "shelter",
    },
    selection = { priority = 10 },
})

-- Orc: worker, base, war camp, and a melee unit.
-- Peons work one to a job and climb onto what they raise: a peon works a
-- spot on the rim of its site for a second and a half, crawls along the
-- wall to the next, and works there, in plain view, open to a raid and in
-- nobody's way, until the walls are up; a repair or a stand only ties one
-- up in the open. Nothing they do goes faster for a second pair of hands.
worker("peon", "orc", { "great_hall", "war_camp", "pig_farm", "watch_tower", "siege_works", "big_rock" }, {
    attendance = { attached = { berths = "rim", stance = { circling = { speed = "0.1", dwell = 30 } } } },
    repair_presence = { present = { crew = 1 } },
    wood_presence = { present = { crew = 1 } },
})
-- The peon crawls round the rim of everything it raises, so every orc
-- structure seats it there.
main_hall("great_hall", "orc", "peon", { rim = { points = rim(3, 3) } })

-- The big rock: a monument to nothing. Four cells across, a minute to
-- raise, and it does nothing at all once it stands — it is there so a
-- gang of peons can be watched crawling round a long job.
define_entity("big_rock", {
    race = "orc",
    location = { domain = "land", size = { 4, 4 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 2 },
    pools = { health = { maximum = 2000 } },
    dying = { time = 2 },
    price = { gold = 50 },
    rise = { time = 1200, pools = { health = "initial" } },
    tags = { "building" },
    berths = { rim = { points = rim(4, 4) } },
})

-- The orc farm is also a shelter, for the workforce alone: peons crawl in
-- one at a time and sit out a raid unseen — the army stands and fights.
-- Nobody fights from a pig sty, and whoever is still inside when it burns
-- burns with it. (Named by type, not tag: the one place the demo admits
-- by exact type name.)
define_entity("pig_farm", {
    race = "orc",
    location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 3, supply_provided = 6,
        cargo_capacity = 4,
        -- A crawl space, not a door: one body a second each way.
        load_range = 1, unload_range = 1,
        load_period = 20, unload_period = 20,
    },
    pools = { health = { maximum = 200 } },
    dying = { time = 2 },
    price = { gold = 40, wood = 20 },
    rise = { time = 60, pools = { health = "initial" } },
    transporter = {
        carries = { types = { "peon" } },
        boarding = "own",
        fate = "destroy",
        conduct = "shelter",
    },
    tags = { "building" },
    berths = { rim = { points = rim(2, 2) } },
})
-- The orc watch tower: what it can be hit by and where it stands are
-- different answers, like the grounded gryphon. It is rooted on the ground
-- and blocks only the ground, so fliers pass over it freely — but it stands
-- tall enough to be shot out of the air, which `targetable` says apart
-- from what it occupies. Occupying the air instead would make it a wall
-- across the sky, which is the fortress's job, not a tower's.
--
-- The watch tower only watches: the farthest eyes on the orc side, the
-- orcs' one detector, and no weapon. The upgrade trades some of that
-- watch for bolts — the guard tower below sees less, detects nothing, and
-- is the orc answer to fliers.
define_entity("watch_tower", {
    race = "orc",
    location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
    targetable = GROUND | AIR,
    stats = {
        sight_range = 12,
    },
    pools = { health = { maximum = 250 } },
    dying = { time = 2 },
    price = { gold = 120, wood = 40 },
    rise = { time = 70, pools = { health = "initial" } },
    tags = { "building" },
    berths = { rim = { points = rim(2, 2) } },
    field_sources = {
        { field = "true_sight", area = 8, growth = "instant", while_rising = "nothing", while_disabled = "nothing" },
    },
    -- The demo's building upgrade: a paid, refundable change in place. The
    -- money is committed up front and comes back in full if the upgrade is
    -- called off — which is what makes starting one cheap to reconsider.
    morphs = {
        { into = "guard_tower", land_pool_carry = { health = "share" },
          time = 60,
          placement = "reserve",
          cancel = "refundable",
          cost = { resources = { gold = 80, wood = 20 } } },
    },
})
-- What the watch tower upgrades into: the same tower, now armed, its bolts
-- reaching every layer. Never built directly — the only way here is
-- through the change above.
define_entity("guard_tower", {
    race = "orc",
    location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
    targetable = GROUND | AIR,
    stats = {
        damage = 14, attack_range = 7, acquire_range = 9, attack_period = 12, damage_point = 5,
        sight_range = 10,
    },
    pools = { health = { maximum = 350 } },
    dying = { time = 2 },
    attack = { targets = GROUND | AIR, projectile = "arrow" },
    tags = { "building" },
    -- The watch tower's price and the upgrade's on top of it, over the
    -- raising and the upgrading together: what the tower cost to have.
    price = { gold = 200, wood = 60 },
    rise = { time = 130, pools = { health = "initial" } },
})
camp("war_camp", "orc", { "grunt", "shaman", "zeppelin" }, { "frenzy_ritual" }, { rim = { points = rim(3, 3) } })

-- The orc siege works: the one building that exists to train a single unit,
-- and gated behind the war camp, so the wagon is a second-thought answer to a
-- dug-in enemy rather than an opening move. Not a camp: it trains no
-- infantry and hosts no research, and its own walls are thinner than one.
define_entity("siege_works", {
    race = "orc",
    location = { domain = "land", size = { 3, 3 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 5 },
    pools = { health = { maximum = 400 } },
    dying = { time = 2 },
    price = { gold = 180, wood = 120 },
    rise = { time = 130, pools = { health = "initial" } },
    repair_ratio = "0.5",
    trainer = { trains = { "war_wagon" } },
    tags = { "building" },
    berths = { rim = { points = rim(3, 3) } },
    requires = { { entity_type = "war_camp" } },
})

define_turret("siege_cannon", {
    targets = GROUND,
    projectile = "cannonball",
    conduct = "on_the_move",
    -- A cannonball leaves no body behind, as the mortar's shell does not.
    slain = "nothing",
})

-- The orc war wagon: the demo's turreted mover, and the only unit whose gun
-- and hull point different ways. It shoots from a mounted cannon rather than
-- by turning to face what it shoots, so it can hold a heading while its gun
-- comes round — which is what carrying a turret buys, and what its own
-- `aim_rate` paces. The hull is ponderous by comparison: it comes about more
-- slowly than the gun and plants its wheels for anything past a right
-- angle (`pivot_angle`), so a wagon told to reverse stands still for half a
-- second before it rolls, while the gun it carries is already round.
--
-- A flat gun: it answers what stands on the ground or floats, and nothing
-- that flies — the guard tower and the zeppelin are the orc answer to air.
-- The arc is narrow, so a target it is not yet bearing on is a target it
-- holds its fire at, and a wagon caught square is a wagon that cannot answer
-- for a moment.
define_entity("war_wagon", {
    race = "orc",
    -- Two cells on a side, like the gryphon, its body the circle inscribed in
    -- that footprint, radius one: the widest body a two-wide gap lets
    -- through, and one that has to round a corner rather than slip past it.
    location = { domain = "ground", size = { 2, 2 }, solidity = "solid", occupancy = { claim = { radius = "1" } } },
    movement = MOVER,
    stats = {
        -- Slow, and heavy enough that a grunt walking into one gives way.
        speed = "0.2", turn_rate = 9, pivot_rate = 18, pivot_angle = 90,
        weight = 6,
        -- One heavy shot on a long cycle: it out-ranges a grunt several times
        -- over and loses to anything that closes while it is reloading.
        damage = 24, attack_range = 6, acquire_range = 8, attack_period = 24,
        damage_point = 10,
        -- The gun comes round a third faster than the rolling hull — half a
        -- turn in fifteen ticks against the hull's twenty — through a
        -- forty-five degree arc.
        aim_rate = 12, attack_arc = 45,
        armor = 2,
        sight_range = 9,
        supply_cost = 2,
    },
    pools = { health = { maximum = 90 } },
    dying = { time = 2 },
    -- The one gun in the demo that does not stop to shoot: it bears on its
    -- own, so the hull can keep to its orders while the cannon works whatever
    -- the wagon rolls past. Mounted amidships, which is where its shells
    -- leave from.
    turrets = {
        { turret = "siege_cannon", at = { 0, 0 }, size = { 2, 2 } },
    },
    price = { gold = 160, wood = 60 },
    train_time = 110,
    tags = { "mechanical" },
    -- Siege leads a mixed selection, like the mortar it answers.
    selection = { priority = 10 },
})
-- Cornered and trained for it: a grunt under 30% of its health hits
-- half again as hard once the ritual is known. A shaman down to his last
-- twenty points of energy recovers breath faster than a rested one.
define_entity_buff("enraged", {
    lasting = { as_long_as = { all = { { health = { under_share = "0.3" } }, { research = "frenzy_ritual" } } } },
    stack = "ignore",
    effects = { { stats = { { entity_stat = "damage", op = "percent", value = "0.5" } } } },
})
define_entity_buff("spent", {
    lasting = { as_long_as = { energy = { under = 20 } } },
    stack = "ignore",
    effects = { { stats = { { entity_stat = "energy_regen", op = "flat", value = "0.2" } } } },
})
define_entity("grunt", {
    race = "orc",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        -- Heavy melee in body as well as armor: four times a worker's
        -- weight on the same one-cell footprint, so a peon walking into a
        -- standing grunt is the one that gives way and slides around it.
        speed = "0.3", turn_rate = 30, pivot_rate = 30, weight = 4,
        damage = 10, attack_range = 1, acquire_range = 5, attack_period = 6, damage_point = 3,
        -- Heavy melee: flat armor blunts each incoming hit.
        armor = 3,
        -- 0.05/tick is a point a second, so a mauled grunt walks off its wounds
        -- over about a minute instead of needing to be replaced.
        sight_range = 8,
        supply_cost = 1,
        cargo_size = 1,
    },
    pools = { health = { maximum = 60, regen = "0.05" } },
    dying = FALLS,
    tags = { "biological" },
    -- An axe reaches what is in the ground layer, ships included, and
    -- nothing that flies.
    attack = { targets = GROUND },
    -- Blood rite: the grunt buys the archer's frenzy with its own blood and
    -- a little gold — regeneration (above) walks the price off afterwards.
    skills = { "blood_rite" },
    passives = { "enraged" },
    price = { gold = 90 },
    train_time = 70,
    selection = { priority = 10 },
})

-- The shaman's fog cloud: called down on any cell, seen or not, it hangs
-- four cells around it.
define_skill("fog_cloud", {
    caster = "entity",
    cooldown = 400,
    cost = { energy = "40" },
    effect = { field = { at = "ground", field = "fog_cloud", area = 4, action = "cover" } },
})
-- Orc support: a shaman that mends one allied unit at a time from its energy
-- pool. The heal takes a target, so casting is button-then-click.
define_entity("shaman", {
    race = "orc",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.3", turn_rate = 30, pivot_rate = 30, weight = 1,
        sight_range = 8,
        supply_cost = 1,
        cargo_size = 1,
    },
    pools = { health = { maximum = 35 }, energy = { maximum = 80, regen = "0.2", initial = { share = "0.25" } } },
    dying = FALLS,
    tags = { "biological" },
    skills = { "second_wind", "withering", "fog_cloud" },
    passives = { "spent" },
    price = { gold = 120 },
    train_time = 80,
    -- Support trails combat units in a mixed selection, like the medic.
    selection = { priority = 5 },
    -- A completed research as a requirement: shamans answer the ritual.
    requires = { { research = "frenzy_ritual" } },
})
