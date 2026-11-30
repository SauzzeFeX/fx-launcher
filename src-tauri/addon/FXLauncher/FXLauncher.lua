-- FX Launcher companion addon.
-- When you log out, exit or /reload, it copies WoW's own per-addon timings
-- (the addon profiler built into the game) into FXLauncherDB, which WoW saves
-- to the WTF folder. FX Launcher reads that file after the game closes.
-- While you play it only counts frames. It changes no settings or CVars.

local KEEP = 30 -- records kept; older ones are dropped
local frames, secs, started = 0, 0, nil

-- Names go into a ";"-separated record, so separators and quotes are replaced.
local function clean(s)
  return (tostring(s):gsub("[;=:\"\\%c]", "_"))
end

local function num(v)
  v = tonumber(v) or 0
  if v ~= v or v < 0 or v > 1e6 then return 0 end -- NaN or nonsense
  return v
end

local function metric(name, m)
  if m == nil then return 0 end
  local ok, v = pcall(C_AddOnProfiler.GetAddOnMetric, name, m)
  return ok and num(v) or 0
end

local function snapshot()
  local now = time()
  local P = C_AddOnProfiler
  local E = Enum and Enum.AddOnProfilerMetric
  local on = (P and P.GetAddOnMetric and E) and 1 or 0
  if on == 1 and P.IsEnabled then
    local ok, v = pcall(P.IsEnabled)
    if ok and v == false then on = 0 end
  end
  local out = { string.format("FXP1;%d;%d;%d;%.1f;%d", started or now, now, frames, secs, on) }
  if on == 1 and C_AddOns and C_AddOns.GetNumAddOns then
    for i = 1, C_AddOns.GetNumAddOns() do
      local name = C_AddOns.GetAddOnInfo(i)
      if name and C_AddOns.IsAddOnLoaded(i) then
        local avg = metric(name, E.SessionAverageTime)
        local peak = metric(name, E.PeakTime)
        local boss = metric(name, E.EncounterAverageTime)
        if avg > 0 or peak > 0 then
          out[#out + 1] = string.format("%s=%.4f:%.3f:%.4f", clean(name), avg, peak, boss)
        end
      end
    end
  end
  return table.concat(out, ";")
end

local f = CreateFrame("Frame")
f:RegisterEvent("PLAYER_LOGIN")
f:RegisterEvent("PLAYER_LOGOUT")
f:SetScript("OnEvent", function(_, event)
  if event == "PLAYER_LOGIN" then
    started = time()
    f:SetScript("OnUpdate", function(_, elapsed)
      frames = frames + 1
      secs = secs + elapsed
    end)
  elseif event == "PLAYER_LOGOUT" then
    if type(FXLauncherDB) ~= "table" then FXLauncherDB = {} end
    if type(FXLauncherDB.s) ~= "table" then FXLauncherDB.s = {} end
    local s = FXLauncherDB.s
    local ok, rec = pcall(snapshot)
    if ok and rec then s[#s + 1] = rec end
    while #s > KEEP do table.remove(s, 1) end
  end
end)
