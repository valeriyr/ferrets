define_ai("orc", {
    period = 20,
    vision = "filtered",
    detection = "detectors",
    think = function(state, view)
        place(view)
        local commands = {}
        local budget = budget_of(view)
        local groups = muster(view)
        local halls = group(groups, "great_hall")
        local workers = group(groups, "peon")
        local camps = group(groups, "war_camp")
        local farms = group(groups, "pig_farm")
        local works = group(groups, "siege_works")
        local grunts = group(groups, "grunt")
        local shamans = group(groups, "shaman")
        local wagons = group(groups, "war_wagon")
        local watch_towers = group(groups, "watch_tower")
        local guard_towers = group(groups, "guard_tower")
        local hall = halls[1]

        keep_workers(commands, budget, hall, halls, workers, "peon")

        -- The war camp, a first pig farm right after it — the frenzy
        -- ritual waits on one — then a farm whenever headroom runs dry,
        -- once production is fed, the siege works the wagons come from (it
        -- requires the camp, so that part of the order is the content's),
        -- and two watch towers after that: one kept as the eyes that find
        -- a cloaked raider, the other hardened into the guard tower.
        local wanted = nil
        if #camps == 0 then
            wanted = "war_camp"
        elseif #farms == 0 then
            wanted = "pig_farm"
        elseif budget.supply < 2 then
            wanted = "pig_farm"
        elseif #works == 0 then
            wanted = "siege_works"
        elseif #watch_towers + #guard_towers < 2 then
            wanted = "watch_tower"
        end
        local builder_id =
            build_next(commands, state, view, workers, hall, wanted, budget)

        -- A tower is hardened only while another watcher stands: the gun
        -- that answers a flier costs the tower its detection, and the side
        -- keeps one watcher. A tower part way through hardening is still
        -- a watch tower, busy with its change, so none is hardened while
        -- one is.
        local hardening = false
        for _, t in ipairs(watch_towers) do
            if not t.idle then hardening = true end
        end
        if #watch_towers >= 2 and #guard_towers == 0 and not hardening then
            for _, t in ipairs(watch_towers) do
                if not t.rising and morph_one(commands, budget, t, "guard_tower") then
                    break
                end
            end
        end
        local need_wood = (wanted ~= nil and budget.wood < cost_of(wanted, "wood"))
            or (#works > 0 and budget.wood < cost_of("war_wagon", "wood"))
        assign_harvesters(commands, state, view, workers, need_wood, builder_id)

        -- The ritual and the pending structure hold their price back from
        -- the army before any unit is queued.
        buy_research(commands, budget, view, "frenzy_ritual", camps)
        reserve(budget, wanted)

        -- A pair of wagons from the siege works, and their price held back
        -- from the camp: a wagon costs several grunts, and grunts queued
        -- against it would drink the stockpile every think it fell short.
        local wagon = nil
        if any_standing(works) and #wagons + count_queued(works, "war_wagon") < 2 then
            wagon = "war_wagon"
        end
        for _, w in ipairs(works) do
            if wagon ~= nil and train_from(commands, budget, w, wagon) then
                wagon = nil
                break
            end
        end
        reserve(budget, wagon)

        -- Army mix: grunts, and a shaman per four once the ritual is in
        -- (shamans require it).
        local ritual_done = contains(view.researched, "frenzy_ritual")
        for _, c in ipairs(camps) do
            local trained = "grunt"
            if ritual_done
                and (#shamans + count_queued(camps, "shaman")) * 4
                    < #grunts + count_queued(camps, "grunt") then
                trained = "shaman"
            end
            if train_from(commands, budget, c, trained) then break end
        end

        -- The farms shelter the workforce: a peon with a raider close by
        -- crawls into the nearest one with room and sits the raid out —
        -- and once no enemy is near a farm, whoever hides inside is let
        -- back out to work. Boarded explicitly: a raided farm is usually
        -- a damaged farm, and a smart send onto one would put the peon to
        -- work repairing it in the open instead of hiding inside.
        for _, w in ipairs(workers) do
            if not w.hidden then
                local threat = nearest(w, view.enemy_entities)
                if threat ~= nil and within(w, threat, 6) then
                    local shelter = nearest(w, farms, function(f)
                        return not f.rising and #f.passengers < 4
                    end)
                    if shelter ~= nil then
                        commands[#commands + 1] = { kind = "select", id = w.id }
                        commands[#commands + 1] = { kind = "board", target = shelter.id }
                    end
                end
            end
        end
        for _, f in ipairs(farms) do
            if #f.passengers > 0 then
                local threat = nearest(f, view.enemy_entities)
                if threat == nil or not within(f, threat, 10) then
                    commands[#commands + 1] = { kind = "unload", holder = f.id }
                end
            end
        end

        -- Blood rite: a healthy grunt with a foe at the gates buys frenzy
        -- with its own blood; before the ritual, while cooling, or too
        -- wounded to pay, the cast is refused for free.
        if ritual_done then
            for _, g in ipairs(grunts) do
                if (g.health or 0) > 20 then
                    local foe = nearest(g, view.enemy_entities)
                    if foe ~= nil and within(g, foe, 5) then
                        commands[#commands + 1] =
                            { kind = "use_skill", skill = "blood_rite", caster = g.id }
                    end
                end
            end
        end

        -- Second wind: each shaman mends the most battered ally in view
        -- that has lost half its health.
        for _, s in ipairs(shamans) do
            if (s.energy or 0) >= 20 then
                local patient = nearest(s, view.my_entities, function(e)
                    local max = content.entities[e.type_name].max_health
                    return e.id ~= s.id and e.health ~= nil and max ~= nil
                        and e.health * 2 < max
                end)
                if patient ~= nil then
                    commands[#commands + 1] = {
                        kind = "use_skill", skill = "second_wind",
                        caster = s.id, target = patient.id,
                    }
                end
            end
        end

        -- The shamans and the wagons walk with the wave: a wagon told to
        -- attack-move would stop at reach and fight like anything else, and
        -- the whole point of its mounted cannon is that it need not.
        local walkers = {}
        for _, e in ipairs(shamans) do walkers[#walkers + 1] = e end
        for _, e in ipairs(wagons) do walkers[#walkers + 1] = e end
        if attack_wave(commands, view, grunts, walkers, hall) then
            -- War drums speed the wave out; refused while cooling or broke.
            commands[#commands + 1] =
                { kind = "use_skill", skill = "war_drums", caster = "player" }
        end

        return commands
    end,
})
