define_ai("human", {
    period = 20,
    vision = "filtered",
    detection = "detectors",
    think = function(state, view)
        place(view)
        local commands = {}
        local budget = budget_of(view)
        local groups = muster(view)
        local halls = group(groups, "town_hall")
        local workers = group(groups, "peasant")
        local camps = group(groups, "training_camp")
        local smithies = group(groups, "blacksmith")
        local bunkers = group(groups, "bunker")
        local archers = group(groups, "archer")
        local mortars = group(groups, "mortar")
        local medics = group(groups, "medic")
        local hall = halls[1]

        keep_workers(commands, budget, hall, halls, workers, "peasant")

        -- The camps, then the forge that unlocks mortars and hosts the
        -- weapon upgrade — a one-time purchase farms would otherwise
        -- always outbid — then a farm whenever headroom runs dry, and
        -- once the army production is fed, the bunker the defense mans.
        local wanted = nil
        if #camps == 0 then
            wanted = "training_camp"
        elseif #smithies == 0 then
            wanted = "blacksmith"
        elseif budget.supply < 2 then
            wanted = "farm"
        elseif #bunkers == 0 then
            wanted = "bunker"
        end
        local builder_id =
            build_next(commands, state, view, workers, hall, wanted, budget)
        -- Wood feeds whatever structure is pending and the upgrade after it.
        local need_wood = (wanted ~= nil and budget.wood < cost_of(wanted, "wood"))
            or (not contains(view.researched, "iron_weapons") and budget.wood < 50)
        assign_harvesters(commands, state, view, workers, need_wood, builder_id)

        -- The upgrade and the pending structure hold their price back from
        -- the army before any unit is queued.
        buy_research(commands, budget, view, "iron_weapons", smithies)
        reserve(budget, wanted)

        -- Army mix: a medic per four archers, a pair of mortars once the
        -- forge stands (they require it), archers otherwise.
        for _, b in ipairs(camps) do
            local trained = "archer"
            if (#medics + count_queued(camps, "medic")) * 4
                < #archers + count_queued(camps, "archer") then
                trained = "medic"
            elseif any_standing(smithies)
                and #mortars + count_queued(camps, "mortar") < 2 then
                trained = "mortar"
            end
            if train_from(commands, budget, b, trained) then break end
        end

        -- Man the bunker: once the army has archers to spare, two step
        -- inside and fire their own bows out, untouchable while it
        -- stands; the rest form the wave. Boarded explicitly — a smart
        -- send onto a damaged bunker would read as a repair intent.
        local bunker = bunkers[1]
        if bunker ~= nil and not bunker.rising and #archers > 2 then
            local manned = #bunker.passengers
            for _, a in ipairs(archers) do
                if manned >= 2 then break end
                if a.idle and not a.hidden then
                    commands[#commands + 1] = { kind = "select", id = a.id }
                    commands[#commands + 1] = { kind = "board", target = bunker.id }
                    manned = manned + 1
                end
            end
        end

        -- Battle focus: an archer with a foe in reach burns its energy on
        -- the damage burst; a cast still cooling down is refused for free.
        for _, a in ipairs(archers) do
            if (a.energy or 0) >= 30 then
                local foe = nearest(a, view.enemy_entities)
                if foe ~= nil and within(a, foe, 7) then
                    commands[#commands + 1] =
                        { kind = "use_skill", skill = "battle_focus", caster = a.id }
                end
            end
        end

        local fighters = {}
        for _, e in ipairs(archers) do fighters[#fighters + 1] = e end
        for _, e in ipairs(mortars) do fighters[#fighters + 1] = e end
        if attack_wave(commands, view, fighters, medics, hall) then
            -- War drums speed the wave out; refused while cooling or broke.
            commands[#commands + 1] =
                { kind = "use_skill", skill = "war_drums", caster = "player" }
        end

        return commands
    end,
})
