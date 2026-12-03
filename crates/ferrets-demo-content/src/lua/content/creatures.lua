-- Brannoch, the Ford-Keeper: the boss's old warden, one of a kind,
-- standing in the shallows of the western ford between the two left
-- corners. Jostling every body, at precedence 10 it displaces every body
-- of the default precedence, its own side's or a player's, enemies
-- included, and none of them moves it; only a higher precedence, a body
-- standing its ground or one that never walks would. Against another of
-- precedence 10 its weight would tell.
define_entity("brannoch", {
    location = { domain = "ground", size = { 2, 2 }, solidity = "solid", occupancy = { claim = { radius = "1" } } },
    movement = { precedence = 10, jostles = RELATIONS.EVERY },
    stats = {
        speed = "0.2", turn_rate = 12, pivot_rate = 12, weight = 12,
        damage = 30, attack_range = 1, acquire_range = 4, attack_period = 12, damage_point = 5,
        armor = 3,
        sight_range = 8,
    },
    pools = { health = { maximum = 900 } },
    dying = { time = 2 },
    tags = { "biological" },
    attack = { targets = GROUND },
})

-- Boars: nobody's beasts rooting by the grove near player 0. At
-- precedence 0, below every other mover, any of them shoves a boar aside
-- and no boar moves one; among themselves, two nobody's bodies standing
-- toward each other as neutral, boars jostle one another by weight.
define_entity("boar", {
    location = { domain = "land", size = 1, solidity = "solid", occupancy = { claim = { radius = "0.4" } } },
    movement = { precedence = 0, jostles = { "neutral" } },
    stats = {
        speed = "0.25", turn_rate = 30, pivot_rate = 30, weight = 2,
        sight_range = 4,
    },
    pools = { health = { maximum = 40 } },
    dying = FALLS,
    tags = { "biological" },
})
