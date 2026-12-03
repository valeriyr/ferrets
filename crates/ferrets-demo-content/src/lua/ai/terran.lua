define_ai("terran", {
    period = 20,
    vision = "filtered",
    detection = "detectors",
    think = function(state, view)
        place(view)
        local commands = {}
        local budget = budget_of(view)
        local groups = muster(view)
        local centers = group(groups, "command_center")
        local scvs = group(groups, "scv")
        local barracks = group(groups, "barracks")
        local factories = group(groups, "factory")
        local labs = group(groups, "tech_lab")
        local comsats = group(groups, "comsat_station")
        local depots = group(groups, "supply_depot")
        local refineries = group(groups, "refinery")
        local turrets = group(groups, "missile_turret")
        local marines = group(groups, "marine")
        local tanks = group(groups, "tank")
        local center = centers[1]

        keep_workers(commands, budget, center, centers, scvs, "scv")

        -- Where each terran primary offers its dock, and what stands
        -- there. The content declares it and the annex must be founded on
        -- that cell exactly; the AI view carries no docks, so the brain
        -- states it again — and siting a primary has to honor it too, or
        -- the annex has nowhere to go.
        local DOCKS = {
            factory = { dx = 3, dy = 0, type_name = "tech_lab" },
            command_center = { dx = 3, dy = 0, type_name = "comsat_station" },
        }

        -- An annex is raised by the building whose dock it stands in, so
        -- the command names that building as the builder and the dock's
        -- own cell as the spot.
        local function dock(commands, primary, annex)
            if primary == nil or primary.rising then return false end
            if not afford(budget, annex.type_name) then return false end
            commands[#commands + 1] = {
                kind = "build", builder = primary.id,
                type_name = annex.type_name,
                x = primary.x + annex.dx, y = primary.y + annex.dy,
            }
            pay(budget, annex.type_name)
            return true
        end

        -- The refinery goes over the gold seam nearest the base and is
        -- mined in its place. The SCV's gold entry names the refinery as
        -- its only source, so until one stands there is no gold to be had
        -- and wood is the whole economy.
        local wanted = nil
        local builder_id = nil
        if #refineries == 0 then
            local seam = center and nearest(center, view.neutral_entities, function(e)
                return e.type_name == "gold_mine" and (e.resource_amount or 0) > 0
            end)
            local in_flight = false
            for _, e in ipairs(view.my_entities) do
                if e.rising then in_flight = true end
            end
            if seam ~= nil and not in_flight
                and (state.build_deadline == nil or view.tick >= state.build_deadline)
                and afford(budget, "refinery") then
                local builder = nil
                for _, w in ipairs(scvs) do
                    if w.idle and not w.hidden then builder = w break end
                end
                builder = builder or scvs[1]
                if builder ~= nil then
                    commands[#commands + 1] = {
                        kind = "build", builder = builder.id,
                        type_name = "refinery", x = seam.x, y = seam.y,
                    }
                    state.build_deadline = view.tick + 200
                    builder_id = builder.id
                end
            end
            reserve(budget, "refinery")
            -- Headroom is still worth having while the gold is off: a
            -- refinery lost late must not stop the base growing.
            if budget.supply < 2 then
                wanted = "supply_depot"
                builder_id = build_next(commands, state, view, scvs, center,
                    wanted, budget, DOCKS[wanted]) or builder_id
            end
        else
            if #barracks == 0 then
                wanted = "barracks"
            elseif budget.supply < 2 then
                wanted = "supply_depot"
            elseif #factories == 0 then
                wanted = "factory"
            -- One turret once the factory stands: the eyes that find a
            -- cloaked raider, and the gun that answers a flier.
            elseif #turrets == 0 then
                wanted = "missile_turret"
            end
            builder_id = build_next(commands, state, view, scvs, center,
                wanted, budget, wanted and DOCKS[wanted])
        end

        -- The annexes, once the buildings that hold them stand: the lab
        -- first, since the tanks wait on it, then the station.
        if #labs == 0 and #factories > 0 then
            dock(commands, factories[1], DOCKS.factory)
        elseif #comsats == 0 and #labs > 0 then
            dock(commands, center, DOCKS.command_center)
        end

        -- Idle SCVs work the refinery, one at a time and inside it, and a
        -- bare seam is not a source they may work at all — so until the
        -- refinery stands there is only wood to fetch.
        local need_wood = (wanted ~= nil and budget.wood < cost_of(wanted, "wood"))
            or (#labs == 0 and budget.wood < cost_of("tech_lab", "wood"))
            or (#comsats == 0 and #labs > 0
                and budget.wood < cost_of("comsat_station", "wood"))
            -- Tanks cost wood where no other race's army does, so once the
            -- lab that gates them stands, an axe stays on wood for them.
            or (#labs > 0 and budget.wood < cost_of("tank", "wood"))
            or #refineries == 0
        for _, w in ipairs(scvs) do
            if w.idle and not w.hidden and w.id ~= builder_id then
                local target = nil
                if need_wood then
                    target = nearest(w, view.neutral_entities, function(e)
                        return e.type_name == "tree" and (e.resource_amount or 0) > 0
                    end)
                    -- Once a refinery stands one axe is enough; before it
                    -- does there is no gold to work, so the rest cut too.
                    if #refineries > 0 then need_wood = false end
                end
                if target == nil then
                    target = nearest(w, refineries, function(r)
                        return not r.rising and (r.resource_amount or 0) > 0
                    end)
                end
                if target ~= nil then
                    commands[#commands + 1] = { kind = "select", id = w.id }
                    commands[#commands + 1] = { kind = "send", target = target.id }
                end
            end
        end

        -- The pending structure holds its price back from the army. Siege
        -- mechanics are left to a player: this brain never plants a tank,
        -- and a research it would not use is a research it should not
        -- hold gold for.
        reserve(budget, wanted)

        -- Marines from the barracks, and a tank per three of them from the
        -- factory — which may only train one with a lab docked to it.
        for _, b in ipairs(barracks) do
            if train_from(commands, budget, b, "marine") then break end
        end
        if any_standing(labs)
            and (#tanks + count_queued(factories, "tank")) * 3 < #marines
        then
            for _, f in ipairs(factories) do
                if train_from(commands, budget, f, "tank") then break end
            end
        end

        attack_wave(commands, view, marines, tanks, center)

        return commands
    end,
})
