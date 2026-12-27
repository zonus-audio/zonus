--[[
  Plays the exported Zonus Surround Pan VST3 in REAPER and renders what it wrote. Each case puts the
  panner on a track as wide as its layout, pans one source to one loudspeaker, and renders the
  master at that width -- so the file says which channel the loudspeaker landed on, as a host
  numbers them.

  Run it from a scratch folder holding `dc2.wav` (two channels, 1 s: channel 1 a constant 0.5,
  channel 2 silent), with the plug-in installed in ~/Library/Audio/Plug-Ins/VST3:

      REAPER -newinst -nosplash -new <scratch>/surround-pan-vst3.lua

  With the user's own profile, as channel-fields.lua: an alternate one stops at REAPER's evaluation
  dialog. It writes, next to itself:
    surround-pan-vst3.log   the plug-in REAPER found, the pins it gave it, every value as REAPER
                            formats it, and which files the renders wrote
    sp-*.wav                the master, one file per case
  and quits. The WAVs are read outside REAPER.
]]

local dir = debug.getinfo (1, 'S').source:match ('^@(.*)[/\\]') or reaper.GetResourcePath()

local mark = io.open (dir .. '/surround-pan-vst3.started', 'w')
if mark then mark:write (debug.getinfo (1, 'S').source) mark:close() end

local log = io.open (dir .. '/surround-pan-vst3.log', 'w')
local function L (...)
  local parts = {}
  for _, v in ipairs ({ ... }) do parts[#parts + 1] = tostring (v) end
  log:write (table.concat (parts, ' ') .. '\n')
  log:flush()
end

local proj = 0
local source = dir .. '/dc2.wav'
local names = { 'VST3:Zonus Surround Pan', 'Zonus Surround Pan' }

local function render (name, channels)
  reaper.GetSetProjectInfo (proj, 'RENDER_SETTINGS', 0, true)      -- master mix
  reaper.GetSetProjectInfo (proj, 'RENDER_BOUNDSFLAG', 0, true)    -- custom time bounds
  reaper.GetSetProjectInfo (proj, 'RENDER_STARTPOS', 0.25, true)
  reaper.GetSetProjectInfo (proj, 'RENDER_ENDPOS', 0.75, true)
  reaper.GetSetProjectInfo (proj, 'RENDER_CHANNELS', channels, true)
  reaper.GetSetProjectInfo (proj, 'RENDER_SRATE', 48000, true)
  reaper.GetSetProjectInfo_String (proj, 'RENDER_FORMAT', 'evaw', true)
  reaper.GetSetProjectInfo_String (proj, 'RENDER_FILE', dir, true)
  reaper.GetSetProjectInfo_String (proj, 'RENDER_PATTERN', name, true)
  reaper.Main_OnCommand (42230, 0) -- File: Render project, using the most recent render settings, auto-close
  local f = io.open (dir .. '/' .. name .. '.wav', 'r')
  if f then f:close() end
  L ('render', name, channels, 'ch, written', f ~= nil)
end

-- The parameter called `name`, by the name the plug-in gives it.
local function param (tr, fx, name)
  for p = 0, reaper.TrackFX_GetNumParams (tr, fx) - 1 do
    local _, n = reaper.TrackFX_GetParamName (tr, fx, p, '')
    if n == name then return p end
  end
  L ('no parameter', name)
  return -1
end

local function set (tr, fx, name, normalised)
  local p = param (tr, fx, name)
  if p < 0 then return end
  reaper.TrackFX_SetParamNormalized (tr, fx, p, normalised)
  local _, shown = reaper.TrackFX_GetFormattedParamValue (tr, fx, p, '')
  L ('  set', name, string.format ('%.4f', normalised), '->', shown)
end

-- One case: a track `channels` wide with the source on it and the panner, `layout` the index of its
-- Layout choice (of eight), one input at x, y. The master is as wide, and it is what is rendered.
local function case (name, channels, layout, x, y)
  L ('case', name)
  reaper.SetMediaTrackInfo_Value (reaper.GetMasterTrack (proj), 'I_NCHAN', channels)
  reaper.InsertTrackAtIndex (0, false)
  local tr = reaper.GetTrack (proj, 0)
  reaper.SetMediaTrackInfo_Value (tr, 'I_NCHAN', channels)

  local it = reaper.AddMediaItemToTrack (tr)
  local tk = reaper.AddTakeToMediaItem (it)
  reaper.SetMediaItemTake_Source (tk, reaper.PCM_Source_CreateFromFile (source))
  reaper.SetMediaItemInfo_Value (it, 'D_POSITION', 0.0)
  reaper.SetMediaItemInfo_Value (it, 'D_LENGTH', 1.0)

  local fx = -1
  for _, n in ipairs (names) do
    fx = reaper.TrackFX_AddByName (tr, n, false, -1)
    if fx >= 0 then L ('  added as', n) break end
  end
  if fx < 0 then
    L ('  the plug-in was not found')
    reaper.DeleteTrack (tr)
    return
  end
  local _, fxName = reaper.TrackFX_GetFXName (tr, fx, '')
  local _, ins, outs = reaper.TrackFX_GetIOSize (tr, fx)
  L ('  fx', fxName, 'pins in', ins, 'out', outs, 'params', reaper.TrackFX_GetNumParams (tr, fx))

  set (tr, fx, 'Layout', layout / 7.0)
  set (tr, fx, 'Inputs', 0.0)              -- 1 of 1..8
  set (tr, fx, 'Input 1 X', (x + 1.0) / 2.0)
  set (tr, fx, 'Input 1 Y', (y + 1.0) / 2.0)
  render (name, channels)
  reaper.DeleteTrack (tr)
end

case ('sp-51-centre', 6, 2, 0.0, 1.0)        -- 5.1, straight ahead: C, the third channel
case ('sp-51-left', 6, 2, -0.577, 1.0)       -- 5.1, 30 degrees left: L, the first
case ('sp-51-left-surround', 6, 2, -1.0, -0.364) -- 5.1, 110 degrees left: Ls, the fifth
case ('sp-714-left-rear', 12, 7, -1.0, -1.0) -- 7.1.4, 135 degrees left: Lrs, the seventh in BS.2051's order

L ('done')
log:close()
reaper.Main_OnCommand (40004, 0) -- File: Quit REAPER
