local MAX_WORKERS = 5
local ARMY_ATTACK_AT = 8
local MAX_QUEUE = 2

-- Candidate structure cells relative to the hall's origin, tried in turn.
local OFFSETS = { { 0, 4 }, { 4, 4 }, { -4, 0 }, { 0, -4 }, { 4, -4 } }

local function cost_of(type_name, kind)
    for _, entry in ipairs(content.entities[type_name].price) do
        if entry.kind == kind then return entry.amount end
    end
    return 0
end

local function afford(budget, type_name)
    return budget.gold >= cost_of(type_name, "gold")
        and budget.wood >= cost_of(type_name, "wood")
end

local function pay(budget, type_name)
    budget.gold = budget.gold - cost_of(type_name, "gold")
    budget.wood = budget.wood - cost_of(type_name, "wood")
end

local function contains(list, name)
    for _, entry in ipairs(list) do
        if entry == name then return true end
    end
    return false
end

local function count_queued(entities, type_name)
    local queued = 0
    for _, e in ipairs(entities) do
        for _, name in ipairs(e.train_queue) do
            if name == type_name then queued = queued + 1 end
        end
    end
    return queued
end

-- The accepted candidate nearest to `from` by squared cell distance;
-- earlier (lower-id) candidates win ties.
local function nearest(from, candidates, accept)
    local best, best_distance = nil, nil
    for _, e in ipairs(candidates) do
        if accept == nil or accept(e) then
            local dx, dy = e.x - from.x, e.y - from.y
            local distance = dx * dx + dy * dy
            if best == nil or distance < best_distance then
                best, best_distance = e, distance
            end
        end
    end
    return best
end

local function within(a, b, cells)
    local dx, dy = a.x - b.x, a.y - b.y
    return dx * dx + dy * dy <= cells * cells
end

-- Gives every listed entity the corner of where this AI takes it to be,
-- as `x` and `y`: its own cells while on the map, its holder's while
-- inside a holder the view names, otherwise the cells it is known by.
-- The order the entities are visited in sets nothing apart.
local function place(view)
    local by_id = {}
    for _, list in ipairs({
        view.my_entities, view.ally_entities, view.enemy_entities, view.neutral_entities,
    }) do
        for _, e in ipairs(list) do by_id[e.id] = e end
    end
    local function corner(e)
        local at = e.footprint or e.untracked
        if at ~= nil then return at.x, at.y end
        local holder = by_id[e.inside]
        if holder == nil then error("a holder the view names is listed") end
        return corner(holder)
    end
    for _, e in pairs(by_id) do
        e.x, e.y = corner(e)
    end
end

-- My entities split by type name; `group` reads a split with a default.
local function muster(view)
    local groups = {}
    for _, e in ipairs(view.my_entities) do
        local list = groups[e.type_name]
        if list == nil then
            list = {}
            groups[e.type_name] = list
        end
        list[#list + 1] = e
    end
    return groups
end

local function group(groups, name)
    return groups[name] or {}
end

local function any_standing(list)
    for _, e in ipairs(list) do
        if not e.rising then return true end
    end
    return false
end

local function budget_of(view)
    return {
        gold = view.resources.gold or 0,
        wood = view.resources.wood or 0,
        supply = view.supply.provided - view.supply.used,
    }
end

-- Keeps the worker line going from the hall.
local function keep_workers(commands, budget, hall, halls, workers, worker_type)
    if hall ~= nil and not hall.rising
        and #workers + count_queued(halls, worker_type) < MAX_WORKERS
        and #hall.train_queue < MAX_QUEUE
        and budget.supply >= 1
        and afford(budget, worker_type) then
        commands[#commands + 1] =
            { kind = "train", trainer = hall.id, type_name = worker_type }
        pay(budget, worker_type)
        budget.supply = budget.supply - 1
    end
end

-- Whether an annex standing in the candidate structure's dock would have
-- room at `(x, y)`. `annex` names the dock's offset and what stands in it,
-- or is nil for a structure that docks nothing.
--
-- The hall is the one building certain to stand beside a candidate cell, so
-- it is what the annex is held against: a dock on the far side of a
-- structure sited to the hall's left points back at the hall, and the gap
-- between them is narrower than the annex needs.
local function fits_annex(view, hall, x, y, annex)
    if annex == nil then return true end
    local annex_size = content.entities[annex.type_name].size
    local hall_size = content.entities[hall.type_name].size
    local annex_x = x + annex.dx
    local annex_y = y + annex.dy
    if annex_x < 0 or annex_y < 0
        or annex_x + annex_size.w > view.map.width
        or annex_y + annex_size.h > view.map.height then
        return false
    end
    -- Clear of the hall on one axis or the other.
    return annex_x >= hall.x + hall_size.w
        or hall.x >= annex_x + annex_size.w
        or annex_y >= hall.y + hall_size.h
        or hall.y >= annex_y + annex_size.h
end

-- Puts up `wanted` (one structure at a time) at ring offsets around the
-- hall. In flight means a site is visibly going up, or a builder was sent
-- recently and may still be walking — a deadline, not a builder watch,
-- because a past builder gone back to harvesting never reads idle again.
-- An invalid placement is a silent no-op that leaves no site behind, so
-- when the deadline lapses the offset ring advances to the next candidate.
-- Returns the chosen builder's id.
local function build_next(commands, state, view, workers, hall, wanted, budget, annex)
    for _, e in ipairs(view.my_entities) do
        if e.rising then return nil end
    end
    if state.build_deadline ~= nil and view.tick < state.build_deadline then
        return nil
    end
    if wanted == nil or hall == nil or not afford(budget, wanted) then
        return nil
    end

    local builder = nil
    for _, w in ipairs(workers) do
        if w.idle and not w.hidden then builder = w break end
    end
    builder = builder or workers[1]
    if builder == nil then return nil end

    for _ = 1, #OFFSETS do
        local offset = OFFSETS[state.build_offset or 1]
        state.build_offset = (state.build_offset or 1) % #OFFSETS + 1
        local x = hall.x + offset[1]
        local y = hall.y + offset[2]
        -- Three cells for the widest structure, and two more beyond it so
        -- there is room on the far side for whatever it docks.
        if x >= 0 and y >= 0
            and x + 5 <= view.map.width and y + 5 <= view.map.height
            and fits_annex(view, hall, x, y, annex) then
            commands[#commands + 1] = {
                kind = "build", builder = builder.id,
                type_name = wanted, x = x, y = y,
            }
            -- Ten seconds to walk there and place before a retry.
            state.build_deadline = view.tick + 200
            state.builder = builder.id
            return builder.id
        end
    end
    return nil
end

-- Idle workers gather gold; one fetches wood while `need_wood`. The wood
-- worker is remembered in `state.wood_worker` while it stays busy; when no
-- worker is idle to take the wood, a busy one other than the builder
-- `build_next` last sent is turned to it, one carrying no load first, so a
-- workforce that never idles is not starved of wood.
local function assign_harvesters(commands, state, view, workers, need_wood, builder_id)
    local function nearest_tree(w)
        return nearest(w, view.neutral_entities, function(e)
            return e.type_name == "tree" and (e.resource_amount or 0) > 0
        end)
    end
    local function send(w, target)
        commands[#commands + 1] = { kind = "select", id = w.id }
        commands[#commands + 1] = { kind = "send", target = target.id }
    end

    -- A remembered worker that idles, or is no longer among the workers,
    -- is forgotten.
    local wood_covered = false
    local builder_present = false
    for _, w in ipairs(workers) do
        if w.id == state.wood_worker and not w.idle then wood_covered = true end
        if w.id == state.builder and not w.idle then builder_present = true end
    end
    if not wood_covered then state.wood_worker = nil end
    if not builder_present then state.builder = nil end
    if wood_covered then need_wood = false end

    for _, w in ipairs(workers) do
        if w.idle and not w.hidden and w.id ~= builder_id then
            local target = nil
            if need_wood then
                target = nearest_tree(w)
                if target ~= nil then state.wood_worker = w.id end
                need_wood = false
            end
            if target == nil then
                target = nearest(w, view.neutral_entities, function(e)
                    return e.type_name == "gold_mine" and (e.resource_amount or 0) > 0
                end)
            end
            if target ~= nil then send(w, target) end
        end
    end

    if need_wood then
        local pulled = nil
        for _, w in ipairs(workers) do
            if not w.idle and not w.hidden and w.id ~= builder_id
                and w.id ~= state.builder then
                if w.carrying == nil then
                    pulled = w
                    break
                end
                pulled = pulled or w
            end
        end
        if pulled ~= nil then
            local target = nearest_tree(pulled)
            if target ~= nil then
                send(pulled, target)
                state.wood_worker = pulled.id
            end
        end
    end
end

-- Queues one `type_name` on `building` when the budget allows. Returns
-- whether the order was placed.
local function train_from(commands, budget, building, type_name)
    if not building.rising and not building.disabled
        and #building.train_queue < MAX_QUEUE
        and budget.supply >= 1
        and afford(budget, type_name) then
        commands[#commands + 1] =
            { kind = "train", trainer = building.id, type_name = type_name }
        pay(budget, type_name)
        budget.supply = budget.supply - 1
        return true
    end
    return false
end

-- Starts `research` at the first standing host when the budget covers it;
-- while it cannot, its price stays earmarked — training may only spend the
-- surplus, so the stockpile climbs toward the upgrade instead of being
-- drunk by the army. A command whose requirements are unmet is refused
-- before payment, so retrying every think costs nothing.
local function buy_research(commands, budget, view, research, hosts)
    if contains(view.researched, research)
        or contains(view.researching, research) then
        return
    end
    if not any_standing(hosts) then return end
    local price = content.researches[research].price
    local gold, wood = price.gold or 0, price.wood or 0
    if budget.gold >= gold and budget.wood >= wood then
        for _, host in ipairs(hosts) do
            if not host.rising then
                commands[#commands + 1] =
                    { kind = "research", researcher = host.id, research = research }
                break
            end
        end
    end
    budget.gold = budget.gold - gold
    budget.wood = budget.wood - wood
end

-- Earmarks a wanted type's price the same way, so what is cheap does not
-- race what is dear to the stockpile — nil reserves nothing.
local function reserve(budget, wanted)
    if wanted ~= nil then
        budget.gold = budget.gold - cost_of(wanted, "gold")
        budget.wood = budget.wood - cost_of(wanted, "wood")
    end
end

-- The stockpile price of `type_name` changing into `into`, per kind.
local function morph_cost_of(type_name, into, kind)
    for _, morph in ipairs(content.entities[type_name].morphs or {}) do
        if morph.into == into then
            for _, entry in ipairs(morph.price) do
                if entry.kind == kind then return entry.amount end
            end
            return 0
        end
    end
    return 0
end

-- Orders `unit` to change into `into` when the budget covers it, busy or
-- not: a fighter is pulled out of its march to grow. Returns whether the
-- order was placed.
local function morph_any(commands, budget, unit, into)
    local gold = morph_cost_of(unit.type_name, into, "gold")
    local wood = morph_cost_of(unit.type_name, into, "wood")
    if not unit.hidden and budget.gold >= gold and budget.wood >= wood then
        commands[#commands + 1] = { kind = "select", id = unit.id }
        commands[#commands + 1] = { kind = "morph", type_name = into }
        budget.gold = budget.gold - gold
        budget.wood = budget.wood - wood
        return true
    end
    return false
end

-- Like morph_any, but leaves a busy unit to its work.
local function morph_one(commands, budget, unit, into)
    if not unit.idle then return false end
    return morph_any(commands, budget, unit, into)
end

-- Once the wave is big enough, pushes it out: fighters attack-move onto
-- the nearest enemy in sight — or, with fog hiding every enemy, toward the
-- far side of the map to scout one out — and escorts (healers) walk along.
-- Returns whether anything marched.
local function attack_wave(commands, view, fighters, walkers, hall)
    if #fighters < ARMY_ATTACK_AT then return false end
    local scout_x, scout_y
    if hall ~= nil then
        scout_x = view.map.width - 1 - hall.x
        scout_y = view.map.height - 1 - hall.y
    end
    local marched = false
    local send = function(unit, kind)
        local target = nearest(unit, view.enemy_entities)
        local tx, ty
        if target ~= nil then
            tx, ty = target.x, target.y
        else
            tx, ty = scout_x, scout_y
        end
        if tx ~= nil then
            commands[#commands + 1] = { kind = "select", id = unit.id }
            commands[#commands + 1] = { kind = kind, x = tx, y = ty }
            marched = true
        end
    end
    -- A garrisoned fighter reads idle (no orders while aboard) but cannot
    -- march; it holds its post instead.
    for _, f in ipairs(fighters) do
        if f.idle and not f.hidden then send(f, "attack_move") end
    end
    -- Walkers are sent, not set on anything: a healer has nothing to attack
    -- with, and a gun that shoots while it rolls works what it passes on the
    -- way without being told to stop for it.
    for _, e in ipairs(walkers) do
        if e.idle and not e.hidden then send(e, "move") end
    end
    return marched
end
