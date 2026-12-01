-- FX Launcher companion addon.
-- When you log out, exit or /reload, it copies WoW's own per-addon timings
-- (the addon profiler built into the game) into FXLauncherDB, which WoW saves
-- to the WTF folder. FX Launcher reads that file after the game closes.
-- While you play it counts frames and notes the kind of place you're in
-- (city or inn, open world, dungeon, raid, PvP) and when it changed: never
-- the place's name. It changes no settings or CVars.

local KEEP = 30 -- records kept; older ones are dropped
local PLACES = 200 -- place changes kept per login
local frames, secs, started = 0, 0, nil
local places, last = {}, nil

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

-- The kind of place, from IsInInstance and IsResting only. c: city or inn
-- (resting), w: open world, d: dungeon or scenario, r: raid, p: battleground
-- or arena, x: anything else (FX shows nothing for it).
local function kind()
  local ok, inside, what = pcall(IsInInstance)
  if not ok then return "x" end
  if inside then
    if what == "raid" then return "r" end
    if what == "pvp" or what == "arena" then return "p" end
    if what == "party" or what == "scenario" then return "d" end
    return "x"
  end
  local ok2, resting = pcall(IsResting)
  if ok2 and resting then return "c" end
  return "w"
end

local function note()
  local k = kind()
  if k == last or #places >= PLACES then return end
  -- The last slot ends the list, so its kind doesn't run on to logout.
  if #places == PLACES - 1 then k = "x" end
  last = k
  places[#places + 1] = string.format("%d:%s", time(), k)
end

local function placesRecord()
  local rec = string.format("FXL1;%d;%d", started or time(), time())
  if #places > 0 then rec = rec .. ";" .. table.concat(places, ";") end
  return rec
end

local function keep(t, rec)
  t[#t + 1] = rec
  while #t > KEEP do table.remove(t, 1) end
end

local f = CreateFrame("Frame")
f:RegisterEvent("PLAYER_LOGIN")
f:RegisterEvent("PLAYER_LOGOUT")
f:RegisterEvent("PLAYER_ENTERING_WORLD")
f:RegisterEvent("ZONE_CHANGED_NEW_AREA")
f:RegisterEvent("PLAYER_UPDATE_RESTING")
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
    if type(FXLauncherDB.p) ~= "table" then FXLauncherDB.p = {} end
    local ok, rec = pcall(snapshot)
    if ok and rec then keep(FXLauncherDB.s, rec) end
    local okp, prec = pcall(placesRecord)
    if okp and prec then keep(FXLauncherDB.p, prec) end
  else
    pcall(note)
  end
end)
