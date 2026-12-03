-- The ground spans three levels: low ground, plateaus and mountains; a
-- soldier below a level does not see onto it. Fliers are over all of them.
local GROUND = define_layer("ground", { level = { from = 1, to = 3 }, relief_blocks = { "ground" } })
local AIR = define_layer("air", { level = 4 })

-- The ground is land, shallow water at the sea's coast and a river's
-- banks, and deep water.
local LAND = define_terrain("land")
local SHALLOW_WATER = define_terrain("shallow_water")
local DEEP_WATER = define_terrain("deep_water")

-- DEFAULT_PRECEDENCE, set by the loader before this file, is the precedence
-- every ordinary mover ranks at among the bodies it meets: above the beasts
-- of the field, below the boss.
--
-- How every ordinary mover here meets other bodies: at the default
-- precedence, jostling its own, its allies' and nobody's bodies, never an
-- enemy's; what it gives way to among them is split by weight.
local MOVER = { precedence = DEFAULT_PRECEDENCE, jostles = { "own", "ally", "neutral" } }

-- Everything on the ground is in one layer and collides with everything
-- else there; the terrains are what tell a ship from a soldier. Soldiers
-- and what they leave wade shallow water; buildings, mines and groves
-- stand on land; the naga swims; ships keep to the water; the sea fortress
-- needs deep water. A flier is over every terrain, and passes over
-- whatever stands on the ground, because nothing there occupies the air
-- but the fortress. On the ground a cliff stops everything but the
-- stilt walker, which strides up and down one level over it; every
-- other body climbs only by a ramp and keeps off a cliff's cells.
define_domain("land", { layer = GROUND, terrains = LAND, cliff_crossing = "ramp" })
define_domain("ground", { layer = GROUND, terrains = LAND | SHALLOW_WATER, cliff_crossing = "ramp" })
define_domain("striding", { layer = GROUND, terrains = LAND | SHALLOW_WATER, cliff_crossing = "cross" })
define_domain("amphibious", {
    layer = GROUND,
    terrains = LAND | SHALLOW_WATER | DEEP_WATER,
    cliff_crossing = "ramp",
})
define_domain("naval", { layer = GROUND, terrains = SHALLOW_WATER | DEEP_WATER, cliff_crossing = "ramp" })
define_domain("deep_naval", { layer = GROUND, terrains = DEEP_WATER, cliff_crossing = "ramp" })
-- What stands in the shallows alone: a shipyard on its coast.
define_domain("shore", { layer = GROUND, terrains = SHALLOW_WATER, cliff_crossing = "ramp" })
define_domain("air", { layer = AIR, terrains = "any" })

-- True sight is what a detector projects. It grants no sight of its own —
-- a turret sees by its own eyes — but whatever hides on the ground or in
-- the air under it is seen by whoever covers it. Lying on every terrain,
-- it reaches over the sea, so a cloaked flier gets no shelter there.
define_field("true_sight", { terrains = "any", spreads_on = GROUND | AIR, decay = "instant", detection = GROUND | AIR })
define_resource("gold")
define_resource("wood")

-- Marks the living, which is what a medic will treat and a worker will not.
-- "building" is pre-registered by the engine.
define_tag("biological")
-- Marks what is mended rather than healed: the tanks, the war wagon and
-- the mortar. A medic passes them by.
define_tag("mechanical")
-- What a death hands on, and the deaths that hand it on: something killed
-- it, or its time ran out. Every ground living unit of every race leaves
-- this, so a necromancer can raise from anyone's dead. A death that takes
-- an entity off the board rather than ending it — a builder consumed by
-- its own site, a canceled construction, a seam built over — leaves
-- nothing, which is why the deaths are named rather than left to the
-- engine's rule.
local FALLS = { time = 2, leaves = { { entity = "corpse", on = { "killed", "expired" } } } }

-- Projectile kinds. Each is registered by name so the renderer can draw an
-- arrow differently from a cannonball, and so several weapons can share one.
-- An arrow and a cannonball follow what they were fired at; a mortar shell is
-- sent to a cell, so a target that keeps moving escapes the burst.
define_projectile("arrow", { speed = "1.0", aim = "entity" })
define_projectile("cannonball", { speed = "0.5", aim = "entity" })
define_projectile("shell", { speed = "0.2", aim = "position" })

-- Frenzy: a burst of speed and damage that reverts on expiry, worn by the
-- human archer's battle focus and the orc grunt's blood rite. Five seconds
-- at 20 Hz, long enough to watch it work and then wear off.
define_entity_buff("frenzy", {
    lasting = { ticks = 100 },
    stack = "refresh",
    effects = { { stats = {
        { entity_stat = "speed", op = "percent", value = "1.0" },
        { entity_stat = "damage", op = "percent", value = "0.5" },
    } } },
})

-- A player-level rallying call: every unit the caster owns moves half again
-- as fast for five seconds, paid from the stockpile and cooled down per
-- player. Cast from its own HUD button. The skill is just the trigger; the
-- effect is an ordinary buff, held by the player instead of any unit.
define_player_buff("war_drums", {
    duration = 100,
    stack = "refresh",
    entity_modifiers = { {
        stats = { { entity_stat = "speed", op = "percent", value = "0.5" } },
    } },
})
define_skill("war_drums", {
    caster = "player",
    cooldown = 300,
    price = { gold = 50 },
    effect = { apply_buff = "war_drums" },
})

-- The spots a worker that attaches to a structure sits at: points every
-- half cell along the footprint's edge, a fifth of a cell in from it, in
-- loop order — so a worker crawling from one to the next goes round the
-- walls, in reach of anything that walks up to them. A group seats one
-- worker per spot unless it says how many.
local function rim(width, height)
    local points = {}
    -- Counted in tenths of a cell, so every point is written from whole
    -- numbers.
    local inset = 2
    local w, h = width * 10, height * 10
    local function decimal(tenths)
        return math.floor(tenths / 10) .. "." .. tenths % 10
    end
    local function point(x, y)
        points[#points + 1] = { decimal(x), decimal(y) }
    end
    for x = 5, w - 5, 5 do point(x, inset) end
    for y = 5, h - 5, 5 do point(w - inset, y) end
    for x = w - 5, 5, -5 do point(x, h - inset) end
    for y = h - 5, 5, -5 do point(inset, y) end
    return points
end

-- The races built from it differ only in how their workers attend a job,
-- not in what they charge or how fast they work, so the ways can be
-- compared side by side: `work` names the builder attendance and the
-- presence kept while mending and while chopping.
local function worker(name, race, builds, work)
    define_entity(name, {
        race = race,
        location = { domain = "ground", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.5" } } },
        movement = MOVER,
        stats = {
            -- The baseline weight everything else is authored against: a
            -- worker is what a crowd is made of, and what gives way in one.
            speed = "0.3", turn_rate = 30, pivot_rate = 30, weight = 1, sight_range = 4,
            -- Mends at the rate it builds, and bills a quarter of the price for
            -- a full restore, so repairing is cheaper than rebuilding. It works
            -- from the next cell over.
            repair_speed = "1.0", repair_cost_factor = "0.25", repair_range = 1,
            -- Raises a site from the next cell over, and works a seam or a
            -- stand of trees from the same distance.
            build_range = 1, harvest_range = 1,
            supply_cost = 1,
            -- One shelter slot: a worker fits in a bunker or a pig farm.
            cargo_size = 1,
        },
        pools = { health = { maximum = 30 } },
        dying = FALLS,
        price = { gold = 50 },
        train_time = 40,
        builder = { builds = builds, attendance = work.attendance },
        -- Workers mend structures and machines at the pace the thing took
        -- to build, and each pays its own share of the bill.
        repairer = {
            repairs = { tags = { "building", "mechanical" } },
            rate = { mode = "production" },
            presence = work.repair_presence,
            cost = { mode = "pro_rata" },
            -- Broke for ten seconds and the job is abandoned.
            patience = 200,
        },
        tags = { "biological" },
        -- A mine shaft holds one worker whoever sinks it; chopping happens in the
        -- open, and how many axes one stand takes is the race's own business.
        resource_carrier = {
            gold = { capacity = 5, time = 20, presence = { hidden = { crew = 1 } } },
            wood = { capacity = 5, time = 20, presence = work.wood_presence },
        },
    })
end

-- `berths` is the seating a race's attaching worker needs on the
-- structure, or nil for a race whose workers never sit on their sites.
local function main_hall(name, race, trains, berths)
    define_entity(name, {
        race = race,
        location = { domain = "land", size = { 3, 3 }, solidity = "solid", occupancy = "static" },
        -- Enough starting headroom for the first few units; farms carry the
        -- army beyond it. Sight reaches the mine placed by the base, so
        -- the economy never depends on a lucky scout.
        stats = { sight_range = 9, supply_provided = 10 },
        pools = { health = { maximum = 800 } },
        dying = { time = 2 },
        price = { gold = 400 },
        rise = { time = 200, pools = { health = "initial" } },
        trainer = { trains = { trains } },
        resource_storage = { "gold", "wood" },
        tags = { "building" },
        berths = berths,
    })
end

local function camp(name, race, trains, researches, berths)
    define_entity(name, {
        race = race,
        location = { domain = "land", size = { 3, 3 }, solidity = "solid", occupancy = "static" },
        stats = { sight_range = 6 },
        pools = { health = { maximum = 500 } },
        dying = { time = 2 },
        price = { gold = 200, wood = 100 },
        rise = { time = 120, pools = { health = "initial" } },
        -- Mends in half the time it took to raise: a camp is quicker to
        -- patch up than to put up.
        repair_ratio = "0.5",
        trainer = trains and { trains = trains },
        researcher = researches,
        tags = { "building" },
        berths = berths,
    })
end
