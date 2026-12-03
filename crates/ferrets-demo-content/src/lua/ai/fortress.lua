local AGGRO_SQ = 100
local MAX_SHIPS = 4
local MAX_QUEUE = 2

define_ai("fortress", {
    period = 20,
    vision = "filtered",
    detection = "detectors",
    think = function(state, view)
        local commands = {}

        local ships, fortresses = {}, {}
        for _, e in ipairs(view.my_entities) do
            if e.type_name == "ship" then ships[#ships + 1] = e
            elseif e.type_name == "sea_fortress" then fortresses[#fortresses + 1] = e
            end
        end

        -- Keep the fleet manned.
        local queued = 0
        for _, f in ipairs(fortresses) do queued = queued + #f.train_queue end
        for _, f in ipairs(fortresses) do
            if not f.rising and #ships + queued < MAX_SHIPS
                and #f.train_queue < MAX_QUEUE then
                commands[#commands + 1] =
                    { kind = "train", trainer = f.id, type_name = "ship" }
                queued = queued + 1
            end
        end

        -- Each idle ship shells the nearest enemy within aggro range.
        for _, s in ipairs(ships) do
            if s.idle and s.footprint ~= nil then
                local best, best_distance = nil, nil
                for _, e in ipairs(view.enemy_entities) do
                    local dx = e.footprint.x - s.footprint.x
                    local dy = e.footprint.y - s.footprint.y
                    local distance = dx * dx + dy * dy
                    if distance <= AGGRO_SQ
                        and (best == nil or distance < best_distance) then
                        best, best_distance = e, distance
                    end
                end
                if best ~= nil then
                    commands[#commands + 1] = { kind = "select", id = s.id }
                    commands[#commands + 1] = { kind = "attack", target = best.id }
                end
            end
        end

        return commands
    end,
})
