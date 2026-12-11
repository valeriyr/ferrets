define_race("human")

-- Farms feed the army: each adds headroom for a handful of units, and losing
-- one blocks new training until the headroom recovers.
local function farm(name, race)
    define_entity(name, {
        race = race,
        location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
        stats = { sight_range = 3, supply_provided = 6 },
        pools = { health = { maximum = 200 } },
        dying = { time = 2 },
        price = { gold = 40, wood = 20 },
        rise = { time = 60, pools = { health = "initial" } },
        tags = { "building" },
    })
end

-- Upgrades: a research that completes applies a permanent player buff, so
-- every unit the player owns — standing or yet to be trained — carries it
-- through the ordinary recompute. Iron weapons is the human weapon upgrade,
-- researched at the blacksmith.
define_player_buff("iron_weapons", {
    stack = "ignore",
    entity_modifiers = { {
        stats = { { entity_stat = "damage", op = "flat", value = "2" } },
    } },
})
define_research("iron_weapons", {
    price = { gold = 100, wood = 50 },
    time = 200,
    buff = "iron_weapons",
})
-- Vitality drill toughens everything the human player has by ten health,
-- and what is already standing gains the ten with it: a full archer stays
-- full, a wounded one is ten the better.
define_player_buff("vitality_drill", {
    stack = "ignore",
    entity_modifiers = { {
        pool_maximums = { { entity_stat = "max_health", op = "flat", value = "10" } },
        pool_shift = "difference",
    } },
})
define_research("vitality_drill", {
    price = { gold = 80, wood = 40 },
    time = 160,
    buff = "vitality_drill",
})
-- Activated abilities, cast from the command card. Battle focus is the
-- archer's self-buff, the frenzy paid in energy.
define_skill("battle_focus", {
    caster = "entity",
    cooldown = 80,
    cost = { energy = "30" },
    effect = { apply_buff = { buff = "frenzy", on = "caster" } },
})
-- Human: worker, base, training camp, and a ranged unit.
-- Peasants work in the open and swarm: any number of them can share a site, a
-- repair or a stand of trees, each adding its own tick of work, so a gang of
-- them raises a building in a fraction of the time one would take.
worker("peasant", "human", { "town_hall", "training_camp", "farm", "blacksmith", "bunker", "shipyard" }, {
    attendance = { present = { crew = "any" } },
    repair_presence = { present = { crew = "any" } },
    wood_presence = { present = { crew = "any" } },
})
main_hall("town_hall", "human", "peasant")
farm("farm", "human")
camp("training_camp", "human", { "archer", "mortar", "medic", "gryphon" })

-- The human garrison: the living step inside and the armed among them fire
-- their own weapons out, untouchable until the walls come down — and when
-- they do, whoever fits through the ruins walks away.
define_entity("bunker", {
    race = "human",
    location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 7,
        cargo_capacity = 4,
        -- Boarding steps over the threshold; unloading spills everyone out
        -- at once, so a garrison empties the moment it is told to.
        load_range = 1, unload_range = 1, load_period = 0, unload_period = 0,
    },
    pools = { health = { maximum = 400 } },
    dying = { time = 2 },
    -- Stone and earthworks: no call on the wood line, which the demo
    -- economy keeps stretched over the upgrades.
    price = { gold = 100 },
    rise = { time = 80, pools = { health = "initial" } },
    transporter = {
        -- Soldiers and the siege tube alike: what shelters here is
        -- whatever can be carried through a door.
        carries = { tags = { "biological", "mechanical" } },
        boarding = "own",
        fate = "eject",
        conduct = "fight",
    },
    tags = { "building" },
    -- The garrison keeps watch for what hides, a little short of how far
    -- it sees.
    field_sources = {
        { field = "true_sight", area = 6, growth = "instant", while_rising = "nothing", while_disabled = "nothing" },
    },
})

-- The human tech building: while one stands, mortars unlock, and it hosts
-- the iron weapons and vitality drill upgrades.
define_entity("blacksmith", {
    race = "human",
    location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 5 },
    pools = { health = { maximum = 350 } },
    dying = { time = 2 },
    price = { gold = 150, wood = 80 },
    rise = { time = 100, pools = { health = "initial" } },
    researcher = { "iron_weapons", "vitality_drill" },
    tags = { "building" },
})
-- The shipyard stands in the shallows of a coast and sets the galleys it
-- trains down on the water beside it.
define_entity("shipyard", {
    race = "human",
    location = { domain = "shore", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
    stats = { sight_range = 7 },
    pools = { health = { maximum = 500 } },
    dying = { time = 2 },
    price = { gold = 150, wood = 100 },
    rise = { time = 100, pools = { health = "initial" } },
    trainer = { trains = { "galley" } },
    tags = { "building" },
})
-- The human warship: it shells the shore and what flies over the water
-- with a slow ball, as the lake boss's ships do.
define_entity("galley", {
    race = "human",
    location = { domain = "naval", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.25", turn_rate = 6, pivot_rate = 9, weight = 6,
        damage = 12, attack_range = 5, acquire_range = 8, attack_period = 10, damage_point = 4,
        sight_range = 12,
        supply_cost = 2,
    },
    pools = { health = { maximum = 120 } },
    dying = { time = 2 },
    tags = { "mechanical" },
    attack = { targets = GROUND | AIR, projectile = "cannonball" },
    price = { gold = 120, wood = 60 },
    train_time = 90,
    selection = { priority = 10 },
})
define_entity("archer", {
    race = "human",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.3", turn_rate = 30, pivot_rate = 30, weight = 1,
        damage = 6, attack_range = 4, acquire_range = 7, attack_period = 7, damage_point = 3,
        -- Sees comfortably past its acquire range, so its circular vision covers
        -- what it can auto-engage.
        sight_range = 10,
        supply_cost = 1,
        cargo_size = 1,
    },
    pools = {
        health = { maximum = 40 },
        -- 0.1/tick is 2 energy a second, so a 30-cost cast is earned over ~15s
        -- rather than handed back instantly: energy gates the skills, not the
        -- cooldowns.
        energy = { maximum = 60, regen = "0.1", initial = { share = "0.25" } },
    },
    dying = FALLS,
    tags = { "biological" },
    -- Anti-armor arrows: extra damage against the (armored) grunt.
    bonus_damage_vs = { grunt = 4 },
    attack = {
        -- The human answer to everything that moves, whatever layer it moves on.
        targets = GROUND | AIR,
        -- A fast arrow: visibly in flight at range 4, but rarely wasted.
        projectile = "arrow",
    },
    -- An energy pool (above) feeds the self-buff burst of speed and damage
    -- that reverts on expiry.
    skills = { "battle_focus" },
    price = { gold = 80 },
    train_time = 60,
    -- Combat units lead a mixed selection over workers.
    selection = { priority = 10 },
})

-- Human support: a medic that restores the living at a flat rate, paying out of
-- its own energy rather than the treasury. Nothing it does touches a building,
-- and only one medic may work a patient at a time.
define_entity("medic", {
    race = "human",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        speed = "0.3", turn_rate = 30, pivot_rate = 30, weight = 1, sight_range = 9,
        -- A flat point of health per tick, whatever the patient is — a unit's
        -- price says nothing about how long it takes to patch up.
        repair_speed = "1.0", repair_range = 2,
        supply_cost = 1,
        cargo_size = 1,
    },
    pools = {
        health = { maximum = 45 },
        -- Half a point of energy per point of health (see the repairer cost
        -- below) means a full 200-point pool restores 400 health across a squad.
        energy = { maximum = 200, regen = "0.2", initial = { share = "0.25" } },
    },
    dying = FALLS,
    tags = { "biological" },
    repairer = {
        repairs = { tags = { "biological" } },
        rate = { mode = "per_tick", health = "1.0" },
        -- Stays on the map beside its patient, and works alone.
        presence = { present = { crew = 1 } },
        cost = { mode = "energy", per_health = "0.5" },
        -- Never gives up: out of energy it waits at the patient and resumes as
        -- the pool refills.
        patience = nil,
    },
    price = { gold = 100 },
    train_time = 70,
    selection = { priority = 8 },
})

-- Human siege: a mortar whose shell travels and bursts, so its damage lands
-- where the shot was aimed rather than on whatever it was tracking.
define_entity("mortar", {
    race = "human",
    location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
    movement = MOVER,
    stats = {
        -- Tube, carriage and crew: heavier than the infantry it walks with,
        -- though nothing like the grunt that can shoulder it aside.
        speed = "0.2", turn_rate = 6, pivot_rate = 12, pivot_angle = 90, weight = 3,
        damage = 14, attack_range = 7, acquire_range = 9, attack_period = 20, damage_point = 8,
        sight_range = 11,
        supply_cost = 1,
        -- The tube and its crew take two shelter slots.
        cargo_size = 2,
    },
    pools = { health = { maximum = 35 } },
    -- A tube on a carriage: it is mended, not healed, and what it leaves
    -- when it falls is wreckage nobody raises anything from.
    dying = { time = 2 },
    tags = { "mechanical" },
    -- Siege: its shells breach walls, so a mortar line takes a base apart
    -- faster than it takes an army.
    bonus_damage_vs = { building = 10 },
    attack = {
        -- Siege fires at the ground, so it must not take aim at what flies: the
        -- blast below already spares fliers, and a mortar allowed to *target*
        -- one would walk into range and drop shells that could never damage it.
        targets = GROUND,
        -- The shell crosses one cell every five ticks, so a target that keeps
        -- moving takes the direct hit while the burst lands behind it.
        projectile = "shell",
        -- Shelled bodies leave nothing to raise: bringing siege is how an
        -- army denies a necromancer its material.
        slain = "nothing",
        splash = {
            shape = "circular",
            core = { area = 1, fraction = "0.5" },
            rings = { { width = 1, fraction = "0.25" } },
            layers = GROUND,
            friendly_fire = true,
        },
    },
    price = { gold = 120, wood = 40 },
    train_time = 90,
    selection = { priority = 10 },
    -- Siege needs the forge: no mortars until a blacksmith stands.
    requires = { { entity_type = "blacksmith" } },
})

-- The human gryphon: one unit in two forms, and the demo's only thing that
-- changes what it *is* while it lives. Grounded it walks and blocks ground;
-- aloft it flies over everything. Both forms are 2x2 and carry one archer who
-- shoots from inside, so the beast has no weapon of its own and the passenger
-- is its only answer to anything.
--
-- The take-off window, as content's own stat: the engine has no built-in
-- notion of a morph-time stat — a transition's `time` may name any declared
-- stat, and this is the one the gryphon's take-off reads. A stat rather
-- than a plain tick count so a buff or research could quicken it.
define_entity_stat("morph_time", 1)

-- Each form names the other, which is why the pair is authored as two types:
-- everything that differs between them — domain, speed, what reaches them — is
-- a type property, and the change is just an edge between the two. Only the
-- grounded form is trainable; the aloft one exists solely as the other end
-- of the change.
local function gryphon(name, domain, targetable, speed, fate, morphs, trainable)
    define_entity(name, {
        race = "human",
        location = { domain = domain, size = { 2, 2 }, solidity = "solid", occupancy = { claim = { radius = "1" } } },
        movement = MOVER,
        targetable = targetable,
        morphs = morphs,
        stats = {
            speed = speed, turn_rate = 18, pivot_rate = 24, pivot_angle = 90,
            weight = 4, sight_range = 10,
            supply_cost = 2,
            -- One rider, who fights from the saddle.
            cargo_capacity = 1,
            load_range = 1, unload_range = 1, load_period = 0, unload_period = 0,
            -- A second to change form, during which it can do nothing else.
            -- The window is the whole cost besides the wing-beat energy:
            -- there is no cooldown, because the commitment is what makes
            -- taking off a decision. A stat so a research could quicken it
            -- — carried by the grounded form alone, since only the
            -- take-off reads it and a buffed dead stat on the aloft form
            -- would only mislead.
            morph_time = trainable and 20 or nil,
        },
        pools = {
            health = { maximum = 180 },
            -- The pool the take-off draws from; shared by both forms so it
            -- carries across the change.
            energy = { maximum = 60, regen = "0.2" },
        },
        dying = { time = 2 },
        transporter = {
            carries = { types = { "archer" } },
            boarding = "own",
            fate = fate,
            conduct = "fight",
        },
        price = trainable and { gold = 200, wood = 60 } or nil,
        train_time = trainable and 110 or nil,
        selection = { priority = 10 },
    })
end
-- Grounded, the beast stands tall enough to be shot out of the air — the
-- case where it is attacked differs from where it stands, since occupying
-- the air would also wall the sky off. Aloft it is answerable where it lives and nowhere
-- else: taking off is exactly what shakes an axe, which is the whole reason
-- to climb.
--
-- The two edges wear different terms on purpose. Taking off checks nothing
-- early — the sky is rarely contested — and costs a beat of energy; landing
-- is free but *reserves* its ground the moment it is ordered, so the spot
-- underneath cannot be built over or wandered onto while the beast descends.
-- Both are committed: mid-change there is no changing back.
--
-- The rider's fate follows the altitude: a beast cut down on the ground
-- spills its archer alive beside the wreck, but one shot out of the sky
-- takes saddle and rider down together — which is the risk that prices
-- the ride.
gryphon("gryphon", "ground", GROUND | AIR, "0.3", "eject", {
    { into = "gryphon_aloft", land_pool_carry = { health = "clamp", energy = "clamp" },
      time = { stat = "morph_time" },
      placement = "revalidate",
      cancel = "committed",
      cost = { energy = "20" } },
}, true)
gryphon("gryphon_aloft", "air", AIR, "0.45", "destroy", {
    -- A plain tick count, where the take-off reads its stat: landing pace
    -- is nothing anyone would research.
    { into = "gryphon", land_pool_carry = { health = "clamp", energy = "clamp" },
      time = 20,
      placement = "reserve",
      cancel = "committed" },
}, false)
