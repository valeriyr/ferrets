define_ai("conclave", {
    period = 20,
    vision = "filtered",
    detection = "detectors",
    think = function(state, view)
        place(view)
        local commands = {}
        local budget = budget_of(view)
        local groups = muster(view)
        local halls = group(groups, "nexus")
        local probes = group(groups, "probe")
        local pylons = group(groups, "pylon")
        local gateways = group(groups, "gateway")
        local cannons = group(groups, "photon_cannon")
        local zealots = group(groups, "zealot")
        local hall = halls[1]

        keep_workers(commands, budget, hall, halls, probes, "probe")

        -- The gateway stands in the nexus's power, so it comes first; a
        -- pylon whenever headroom runs dry, and once production is fed the
        -- cannon.
        local wanted = nil
        if #gateways == 0 then
            wanted = "gateway"
        elseif budget.supply < 2 then
            wanted = "pylon"
        elseif #cannons == 0 then
            wanted = "photon_cannon"
        end
        local builder_id =
            build_next(commands, state, view, probes, hall, wanted, budget)
        local need_wood = wanted ~= nil and budget.wood < cost_of(wanted, "wood")
        assign_harvesters(commands, state, view, probes, need_wood, builder_id)

        -- The pending structure holds its price back from the army.
        reserve(budget, wanted)

        -- An observer once two zealots stand, so the army marches with
        -- an eye that sees through cloaks; zealots otherwise.
        local observers = group(groups, "observer")
        local next_unit = (#observers == 0 and #zealots >= 2) and "observer" or "zealot"
        for _, gateway in ipairs(gateways) do
            if train_from(commands, budget, gateway, next_unit) then break end
        end

        attack_wave(commands, view, zealots, {}, hall)

        return commands
    end,
})
