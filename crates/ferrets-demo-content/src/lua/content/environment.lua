-- A body: raceless, ownerless, claiming no cell, lying there thirty
-- seconds whether or not anybody raises anything from it. The "remains"
-- tag is the engine's own, like "building": what wears it lies where it is
-- left, answers to nobody, and is gone when its lifetime runs out.
define_entity("corpse", {
    location = { domain = "ground", size = 1, solidity = "passable", occupancy = "static" },
    tags = { "remains" },
    stats = { lifetime = 600 },
})

-- A standing stone: neutral, unbreakable, and two levels tall, so it
-- hides what lies behind it from everyone on the ground around it.
define_entity("standing_stone", {
    location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
    blocks_sight = { height = 2, of = RELATIONS.EVERY },
})

-- Neutral resource sources.
define_entity("gold_mine", {
    location = { domain = "land", size = { 2, 2 }, solidity = "solid", occupancy = "static" },
    resource_source = { kind = "gold", depletion = "persist" },
})
-- A tree seats one worker in its canopy; a gold mine seats nobody, so a
-- worker that sits on its source needs something built over the mine.
define_entity("tree", {
    location = { domain = "land", size = 1, solidity = "solid", occupancy = "static" },
    resource_source = { kind = "wood", depletion = "destroy" },
    berths = { canopy = { points = { { "0.5", "0.5" } } } },
})
