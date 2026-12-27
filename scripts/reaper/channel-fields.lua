--[[
  Writes a REAPER session that sets every channel field Zonus's importer reads, and hears what
  REAPER does with them. The importer's tests hold lines copied
  from what this wrote and levels from what it rendered, so what they check is REAPER's, not a guess.

  Run it from a scratch folder holding `tagged6.wav` (six channels, channel k a constant (k+1)/8) and
  `tagged64.wav` (64 channels, channel k at (k+1)/128):

      REAPER -newinst -nosplash -new <scratch>/channel-fields.lua

  With the user's own profile: an alternate one (`-cfgfile`) is unlicensed, and REAPER then stops at
  its evaluation dialog before any script runs. The profile gains a recent-project entry.

  It writes, next to itself:
    channel-fields.RPP    the session: track widths, sends, parent sends, hardware outputs, take modes
    channel-fields.log    each setting as set and as read back, every take channel mode as heard
                          on both sources, and which files the renders wrote
    pan-*.wav             the master (six wide) with one six-channel track panned left, right, centre
    send-*.wav            the master (eight wide) through one send, set as the file name says
    parent-*.wav          the master (eight wide) through one track's parent feed
  and quits. The WAVs are read outside REAPER; the log's "o3=s5" is output channel 3 holding source
  channel 5.
]]

local dir = debug.getinfo (1, 'S').source:match ('^@(.*)[/\\]') or reaper.GetResourcePath()

-- A mark first: when nothing else appears, it tells "the script never ran" (REAPER stopped at a
-- dialog) from "it ran and failed".
local mark = io.open (dir .. '/channel-fields.started', 'w')
if mark then mark:write (debug.getinfo (1, 'S').source) mark:close() end

local log = io.open (dir .. '/channel-fields.log', 'w')
local function L (...)
  local parts = {}
  for _, v in ipairs ({ ... }) do parts[#parts + 1] = tostring (v) end
  log:write (table.concat (parts, ' ') .. '\n')
  log:flush()
end

local proj = 0
local source = dir .. '/tagged6.wav'

local function track (name, channels)
  local i = reaper.CountTracks (proj)
  reaper.InsertTrackAtIndex (i, false)
  local tr = reaper.GetTrack (proj, i)
  reaper.GetSetMediaTrackInfo_String (tr, 'P_NAME', name, true)
  reaper.SetMediaTrackInfo_Value (tr, 'I_NCHAN', channels)
  L ('track', i, name, 'I_NCHAN set', channels, 'read', reaper.GetMediaTrackInfo_Value (tr, 'I_NCHAN'))
  return tr
end

local function item (tr, position, chanmode)
  local it = reaper.AddMediaItemToTrack (tr)
  local tk = reaper.AddTakeToMediaItem (it)
  reaper.SetMediaItemTake_Source (tk, reaper.PCM_Source_CreateFromFile (source))
  reaper.SetMediaItemInfo_Value (it, 'D_POSITION', position)
  reaper.SetMediaItemInfo_Value (it, 'D_LENGTH', 1.0)
  reaper.SetMediaItemTakeInfo_Value (tk, 'I_CHANMODE', chanmode)
  reaper.GetSetMediaItemTakeInfo_String (tk, 'P_NAME', 'mode ' .. chanmode, true)
  return it, tk
end

-- One sample of every channel a take plays, through REAPER's own reader.
local function heard (tk)
  local acc = reaper.CreateTakeAudioAccessor (tk)
  local buf = reaper.new_array (6)
  local got = reaper.GetAudioAccessorSamples (acc, 48000, 6, 0.5, 1, buf)
  reaper.DestroyAudioAccessor (acc)
  local out = {}
  for c = 1, 6 do out[#out + 1] = string.format ('%.4f', buf[c]) end
  return got, table.concat (out, ' ')
end

local function send (from, to, category, index, vol, src, dst, mono)
  reaper.SetTrackSendInfo_Value (from, category, index, 'D_VOL', vol)
  reaper.SetTrackSendInfo_Value (from, category, index, 'I_SRCCHAN', src)
  reaper.SetTrackSendInfo_Value (from, category, index, 'I_DSTCHAN', dst)
  reaper.SetTrackSendInfo_Value (from, category, index, 'B_MONO', mono)
  L ('send category', category, 'vol', vol, 'set src', src, 'dst', dst, 'mono', mono,
     'read src', reaper.GetTrackSendInfo_Value (from, category, index, 'I_SRCCHAN'),
     'dst', reaper.GetTrackSendInfo_Value (from, category, index, 'I_DSTCHAN'),
     'mono', reaper.GetTrackSendInfo_Value (from, category, index, 'B_MONO'))
end

-- Which source channel each of a buffer's channels carries: tags are (k+1)/scale, so "o3=s5" says
-- output channel 3 holds source channel 5, "o3=s5x0.5" at half its level, "o3=?0.4375" a mix.
local function decode (values, scale)
  local out = {}
  for c, v in ipairs (values) do
    if math.abs (v) > 1e-4 then
      local k = v * scale - 1
      local nearest = math.floor (k + 0.5)
      if math.abs (k - nearest) < 1e-3 then
        out[#out + 1] = string.format ('o%d=s%d', c, nearest + 1)
      else
        local half = v * 2 * scale - 1
        local nh = math.floor (half + 0.5)
        if math.abs (half - nh) < 1e-3 then out[#out + 1] = string.format ('o%d=s%dx0.5', c, nh + 1)
        else out[#out + 1] = string.format ('o%d=?%.4f', c, v) end
      end
    end
  end
  return #out > 0 and table.concat (out, ' ') or 'silence'
end

local function render (name, channels)
  reaper.GetSetProjectInfo (proj, 'RENDER_SETTINGS', 0, true)      -- master mix
  reaper.GetSetProjectInfo (proj, 'RENDER_BOUNDSFLAG', 0, true)    -- custom time bounds
  reaper.GetSetProjectInfo (proj, 'RENDER_STARTPOS', 0.25, true)
  reaper.GetSetProjectInfo (proj, 'RENDER_ENDPOS', 0.75, true)
  reaper.GetSetProjectInfo (proj, 'RENDER_CHANNELS', channels or 6, true)
  reaper.GetSetProjectInfo (proj, 'RENDER_SRATE', 48000, true)
  reaper.GetSetProjectInfo_String (proj, 'RENDER_FORMAT', 'evaw', true)
  reaper.GetSetProjectInfo_String (proj, 'RENDER_FILE', dir, true)
  reaper.GetSetProjectInfo_String (proj, 'RENDER_PATTERN', name, true)
  local _, targets = reaper.GetSetProjectInfo_String (proj, 'RENDER_TARGETS', '', false)
  reaper.Main_OnCommand (42230, 0) -- File: Render project, using the most recent render settings, auto-close
  local f = io.open (dir .. '/' .. name .. '.wav', 'rb')
  L ('render', name, 'targets', targets, 'written', f ~= nil)
  if f then f:close() end
end

local ok, err = pcall (function()
  L ('REAPER', reaper.GetAppVersion())
  local master = reaper.GetMasterTrack (proj)
  reaper.SetMediaTrackInfo_Value (master, 'I_NCHAN', 6)
  L ('master I_NCHAN read', reaper.GetMediaTrackInfo_Value (master, 'I_NCHAN'))

  -- Sends: each told apart by its volume, so a line in the file is matched to the setting that made it.
  local src = track ('Src', 6)
  item (src, 0, 0)
  local dst = track ('Dst', 8)
  local sends = {
    { 0.11, 0,        0,        0 },  -- stereo 1/2 -> 1/2, the default
    { 0.12, 2,        4,        0 },  -- 3/4 -> 5/6
    { 0.13, 1024 + 4, 1,        0 },  -- mono channel 5 -> channel 2
    { 0.14, 2048,     2,        0 },  -- four channels 1-4 -> 3-6
    { 0.15, 3072,     0,        0 },  -- six channels 1-6 -> 1-6
    { 0.16, 0,        1024 + 6, 0 },  -- 1/2 mixed to mono -> channel 7
    { 0.17, 0,        0,        1 },  -- B_MONO
    { 0.18, -1,       0,        0 },  -- no audio
  }
  for _, s in ipairs (sends) do
    local index = reaper.CreateTrackSend (src, dst)
    send (src, dst, 0, index, s[1], s[2], s[3], s[4])
  end

  -- Parent sends: offset and count.
  for _, p in ipairs ({ { 'P off2 nch0', 2, 0 }, { 'P off0 nch2', 0, 2 }, { 'P off3 nch1', 3, 1 },
                        { 'P off2 nch4', 2, 4 } }) do
    local tr = track (p[1], 6)
    reaper.SetMediaTrackInfo_Value (tr, 'C_MAINSEND_OFFS', p[2])
    reaper.SetMediaTrackInfo_Value (tr, 'C_MAINSEND_NCH', p[3])
    L ('parent', p[1], 'read offs', reaper.GetMediaTrackInfo_Value (tr, 'C_MAINSEND_OFFS'),
       'nch', reaper.GetMediaTrackInfo_Value (tr, 'C_MAINSEND_NCH'))
  end

  -- Hardware outputs.
  local hw = track ('Hw', 6)
  for _, h in ipairs ({ { 0.21, 2, 4 }, { 0.22, 1024 + 1, 1024 + 6 }, { 0.23, 2048, 0 } }) do
    local index = reaper.CreateTrackSend (hw, nil)
    send (hw, nil, 1, index, h[1], h[2], h[3], 0)
  end

  -- The master's own hardware output: four of its channels onto outputs 3-6.
  local masterOut = reaper.CreateTrackSend (master, nil)
  send (master, nil, 1, masterOut, 0.31, 2048, 2, 0)

  -- Take channel modes, stored.
  local modes = track ('Modes', 2)
  for i, m in ipairs ({ 1, 2, 3, 4, 5, 6, 7, 8, 67, 68, 69 }) do item (modes, i - 1, m) end

  -- Take channel modes, heard: what a take in each mode plays on its first six channels.
  local probe = track ('Probe', 6)
  local _, tk = item (probe, 0, 0)
  for m = 0, 200 do
    reaper.SetMediaItemTakeInfo_Value (tk, 'I_CHANMODE', m)
    local got, values = heard (tk)
    L ('chanmode', m, 'read', reaper.GetMediaItemTakeInfo_Value (tk, 'I_CHANMODE'), 'got', got, 'heard', values)
  end
  reaper.SetMediaItemTakeInfo_Value (tk, 'I_CHANMODE', 0)

  reaper.Main_SaveProjectEx (proj, dir .. '/channel-fields.RPP', 8)
  L ('saved', dir .. '/channel-fields.RPP')

  -- Pan on a six-channel track: which of the master's six channels it moves.
  for i = 0, reaper.CountTracks (proj) - 1 do
    reaper.SetMediaTrackInfo_Value (reaper.GetTrack (proj, i), 'B_MUTE', 1)
  end
  local pan = track ('Pan', 6)
  item (pan, 0, 0)
  L ('pan track I_PANMODE', reaper.GetMediaTrackInfo_Value (pan, 'I_PANMODE'),
     'D_PANLAW', reaper.GetMediaTrackInfo_Value (pan, 'D_PANLAW'))
  for _, p in ipairs ({ { 'pan-centre', 0 }, { 'pan-left', -1 }, { 'pan-right', 1 } }) do
    reaper.SetMediaTrackInfo_Value (pan, 'D_PAN', p[2])
    render (p[1])
  end

  -- Routing, heard: one send or one parent feed at a time, the master eight wide, rendered.
  for i = 0, reaper.CountTracks (proj) - 1 do
    reaper.SetMediaTrackInfo_Value (reaper.GetTrack (proj, i), 'B_MUTE', 1)
  end
  reaper.SetMediaTrackInfo_Value (master, 'I_NCHAN', 8)
  local rsrc = track ('RSrc', 6)
  item (rsrc, 0, 0)
  local rdst = track ('RDst', 8)
  reaper.SetMediaTrackInfo_Value (rsrc, 'B_MAINSEND', 0)
  local index = reaper.CreateTrackSend (rsrc, rdst)
  for _, c in ipairs ({ { 'send-default', 0, 0, 0 }, { 'send-34to56', 2, 4, 0 }, { 'send-mono5to2', 1028, 1, 0 },
                        { 'send-quad1to3', 2048, 2, 0 }, { 'send-mixmono7', 0, 1030, 0 },
                        { 'send-bmono', 0, 0, 1 }, { 'send-mono5to2-mixmono', 1028, 1025, 0 } }) do
    send (rsrc, rdst, 0, index, 1.0, c[2], c[3], c[4])
    render (c[1], 8)
  end
  reaper.RemoveTrackSend (rsrc, 0, index)
  reaper.SetMediaTrackInfo_Value (rdst, 'B_MUTE', 1)
  reaper.SetMediaTrackInfo_Value (rsrc, 'B_MAINSEND', 1)
  for _, c in ipairs ({ { 'parent-off3-nch1', 3, 1 }, { 'parent-off2-nch0', 2, 0 }, { 'parent-off2-nch4', 2, 4 },
                        { 'parent-off0-nch2', 0, 2 } }) do
    reaper.SetMediaTrackInfo_Value (rsrc, 'C_MAINSEND_OFFS', c[2])
    reaper.SetMediaTrackInfo_Value (rsrc, 'C_MAINSEND_NCH', c[3])
    render (c[1], 8)
  end

  -- Take channel modes on a 64-channel source, so the ends of the mono and the pair ranges are heard
  -- rather than inferred from six channels.
  local wide = track ('Probe64', 64)
  local _, tk64 = item (wide, 0, 0)
  reaper.SetMediaItemTake_Source (tk64, reaper.PCM_Source_CreateFromFile (dir .. '/tagged64.wav'))
  for m = 0, 140 do
    reaper.SetMediaItemTakeInfo_Value (tk64, 'I_CHANMODE', m)
    local acc = reaper.CreateTakeAudioAccessor (tk64)
    local buf = reaper.new_array (64)
    reaper.GetAudioAccessorSamples (acc, 48000, 64, 0.25, 1, buf)
    reaper.DestroyAudioAccessor (acc)
    local values = {}
    for c = 1, 64 do values[c] = buf[c] end
    L ('chanmode64', m, decode (values, 128))
  end

  reaper.Main_SaveProjectEx (proj, dir .. '/pan-probe.RPP', 8)
end)

L ('done', ok, err)
log:close()
reaper.Main_OnCommand (40004, 0) -- File: Quit REAPER
