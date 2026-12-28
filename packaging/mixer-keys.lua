-- mixer: optional global shortcuts. Read only data, never evaluate user input.
do
    local config = os.getenv("XDG_CONFIG_HOME")
    if not config or config == "" then config = os.getenv("HOME") .. "/.config" end
    local file = io.open(config .. "/graphite-mixer/shortcuts.toml", "r")
    if file then
        local commands = {show = "", toggle = " --toggle", up = " --up", down = " --down", mute = " --mute", mic_mute = " --mic-mute"}
        local modifiers = {ALT=true, CTRL=true, SHIFT=true, SUPER=true}
        -- Only a user-invoked show/toggle may request focus. GTK can reuse
        -- a hidden process, so wait for its Wayland surface to be mapped.
        local pending
        local function mixerWindow()
            local main
            for _, w in ipairs(hl.get_windows()) do
                if w.class == "io.github.graphite.Mixer" and w.mapped and not w.hidden then
                    if w.title == "Настройки" or w.title == "Settings" then return w end
                    if w.title == "mixer" then main = w end
                end
            end
            return main
        end
        local function launch(action, cmd)
            if pending then pending:set_enabled(false); pending = nil end
            local current = mixerWindow()
            if current and action == "show" then
                hl.dispatch(hl.dsp.focus({window = current}))
                return
            end
            hl.dispatch(cmd)
            if current then return end -- toggle hid the window
            local tries = 0
            pending = hl.timer(function()
                tries = tries + 1
                local w = mixerWindow()
                if w or tries >= 40 then
                    pending:set_enabled(false)
                    pending = nil
                    if w then hl.dispatch(hl.dsp.focus({window = w})) end
                end
            end, {timeout = 50, type = "repeat"})
        end
        for line in file:lines() do
            local action, combo = line:match('^([a-z_]+) = "([%w_+]+)"$')
            if action and commands[action] then
                local mods, key = combo:match("^(.+)%+([%w_]+)$")
                local valid = mods ~= nil
                for mod in (mods or ""):gmatch("[^+]+") do
                    if not modifiers[mod] then valid = false end
                end
                if valid and key then
                    local keys = combo:gsub("%+", " + ")
                    local cmd = hl.dsp.exec_cmd("mixer" .. commands[action])
                    local handler = cmd
                    if action == "show" or action == "toggle" then
                        handler = function() launch(action, cmd) end
                    end
                    hl.bind(keys, handler,
                            {description = "graphite-mixer:" .. action})
                end
            end
        end
        file:close()
    end
end
