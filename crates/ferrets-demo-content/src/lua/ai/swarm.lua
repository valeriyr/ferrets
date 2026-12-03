define_ai("swarm", {
    period = 20,
    vision = "filtered",
    detection = "detectors",
    think = function(state, view)
        place(view)
        local commands = {}
        local budget = budget_of(view)
        local groups = muster(view)
        local hatcheries = group(groups, "hatchery")
        local hive_cocoons = group(groups, "hive_cocoon")
        local hives = group(groups, "hive")
        local larvae = group(groups, "larva")
        local eggs = group(groups, "egg")
        local drones = group(groups, "drone")
        local pits = group(groups, "spawning_pit")
        local tumors = group(groups, "tumor")
        local swarmlings = group(groups, "swarmling")
        -- What a killed structure spills fights for the few seconds it
        -- has, rather than standing over the ruin waiting to be noticed.
        local hatchlings = group(groups, "hatchling")
        local cocoons = group(groups, "cocoon")
        local ravagers = group(groups, "ravager")
        local hall = hives[1] or hive_cocoons[1] or hatcheries[1]

        -- Grows one larva into `into`, a unit that takes `supply`, when
        -- the budget and the headroom allow; a larva already taken this
        -- think is passed over. Returns whether the order was placed.
        local taken = {}
        local function grow(into, supply)
            if budget.supply < supply then return false end
            for _, larva in ipairs(larvae) do
                if not taken[larva.id] and morph_one(commands, budget, larva, into) then
                    taken[larva.id] = true
                    budget.supply = budget.supply - supply
                    return true
                end
            end
            return false
        end

        -- Headroom first: with the supply nearly spent and no egg on the
        -- way, one larva becomes an overlord. Then the worker line: every
        -- egg is taken to be a drone on the way while drones are short.
        if budget.supply < 2 and #eggs == 0 then grow("overlord", 0) end
        if #drones + #eggs < MAX_WORKERS then grow("drone", 1) end

        -- The pit first, and once the army is fed a tumor that carries the
        -- creep outward. Each costs the drone that becomes it, which the
        -- worker line replaces.
        local wanted = nil
        if #pits == 0 then
            wanted = "spawning_pit"
        elseif #tumors == 0 then
            wanted = "tumor"
        end
        local builder_id =
            build_next(commands, state, view, drones, hall, wanted, budget)
        -- Wood is cut for what is next in line: the wanted structure,
        -- then the hive, then the ravagers the hive unlocks.
        local wood_wanted = 0
        if wanted ~= nil then wood_wanted = cost_of(wanted, "wood") end
        if any_standing(pits) then
            if #hives == 0 and #hive_cocoons == 0 then
                wood_wanted = wood_wanted + morph_cost_of("hatchery", "hive", "wood")
            else
                wood_wanted = wood_wanted + morph_cost_of("swarmling", "ravager", "wood")
            end
        end
        assign_harvesters(commands, state, view, drones, budget.wood < wood_wanted, builder_id)

        -- The pending structure holds its price back from the army.
        reserve(budget, wanted)

        -- The hall grows into a hive once the pit stands, its larvae
        -- riding the cocoon's berths across; until it can pay, the
        -- hive's price is held back from the army.
        if any_standing(pits) and #hives == 0 and #hive_cocoons == 0 then
            local grown = false
            for _, hatchery in ipairs(hatcheries) do
                if morph_one(commands, budget, hatchery, "hive") then
                    grown = true
                    break
                end
            end
            if not grown then
                budget.gold = budget.gold - morph_cost_of("hatchery", "hive", "gold")
                budget.wood = budget.wood - morph_cost_of("hatchery", "hive", "wood")
            end
        end

        -- One swarmling in four grows into a ravager, cocoons counting
        -- as ravagers on the way; the growth is refused for free before
        -- the hive stands.
        if any_standing(hives)
            and (#ravagers + #cocoons) * 4 < #swarmlings then
            for _, s in ipairs(swarmlings) do
                if morph_any(commands, budget, s, "ravager") then break end
            end
        end

        if any_standing(pits) then grow("swarmling", 1) end

        local fighters = {}
        for _, e in ipairs(swarmlings) do fighters[#fighters + 1] = e end
        for _, e in ipairs(ravagers) do fighters[#fighters + 1] = e end
        for _, e in ipairs(hatchlings) do fighters[#fighters + 1] = e end
        attack_wave(commands, view, fighters, {}, hall)

        return commands
    end,
})
