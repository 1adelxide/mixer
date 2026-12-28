-- Run from project root with lua tests/shortcut-focus.lua
local bindings, windows, sent, timers = {}, {}, {}, {}
local original = io.open
io.open = function()
    return {lines=function() return ('show = "ALT+equal"\ntoggle = "CTRL+M"\nup = "ALT+U"'):gmatch('[^\n]+') end, close=function() end}
end
hl = {
    get_windows=function() return windows end,
    bind=function(k,v) bindings[k]=v end,
    dispatch=function(v) table.insert(sent,v) end,
    dsp={exec_cmd=function(s) return s end,focus=function(t) return t.window end},
    timer=function(cb)
        local t={tick=cb,enabled=true,set_enabled=function(self,v) self.enabled=v end}
        table.insert(timers,t)
        return t
    end
}
dofile("packaging/mixer-keys.lua")
io.open=original
local show=bindings["ALT + equal"]
local main={class="io.github.graphite.Mixer",title="mixer",mapped=true}
windows[1]={class="other",title="mixer",mapped=true}
show()
assert(sent[1]=="graphite-mixer")
timers[1].tick()
assert(#sent==1)
windows[2]=main
timers[1].tick()
assert(sent[2]==main and not timers[1].enabled)
show()
assert(sent[3]==main)
bindings["CTRL + M"]()
assert(sent[4]=="graphite-mixer --toggle" and #timers==1)
windows[2]=nil
bindings["CTRL + M"]()
assert(sent[5]=="graphite-mixer --toggle")
for _=1,40 do timers[2].tick() end
assert(not timers[2].enabled and #sent==5)
assert(bindings["ALT + U"]=="graphite-mixer --up")
print("show, delayed map, toggle, timeout, non-window actions OK")
