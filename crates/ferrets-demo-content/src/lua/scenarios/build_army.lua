define_scenario("build_army", {
    period = 10,
    objectives = {
        { id = "camp", label = "Build a Training Camp" },
        { id = "archers", label = "Train 3 Archers" },
    },
    check = function(state, view)
        local camps, archers = 0, 0
        for _, entity in ipairs(view.my_entities) do
            if entity.type_name == "training_camp" and not entity.rising then
                camps = camps + 1
            elseif entity.type_name == "archer" then
                archers = archers + 1
            end
        end

        local built = camps >= 1
        local trained = archers >= 3

        local outcome = "ongoing"
        if built and trained then
            outcome = "victory"
        elseif #view.my_entities == 0 then
            -- Everything is gone; the mission is lost.
            outcome = "defeat"
        end

        return {
            objectives = { camp = built, archers = trained },
            outcome = outcome,
        }
    end,
})
