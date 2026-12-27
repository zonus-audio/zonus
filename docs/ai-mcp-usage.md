# Connect an MCP client to Zonus

Open the project in Zonus, then go to **Settings > AI Assistance** and turn **Local agent endpoint**
on. Keep Zonus running while you connect the client. The endpoint is off by default and the setting
is remembered.

Use the absolute path to the `zonus-mcp` executable shipped with the running version of Zonus.

| Platform | Executable |
| --- | --- |
| macOS | `/Applications/Zonus.app/Contents/MacOS/zonus-mcp` |
| Linux | `~/.local/opt/zonus/zonus-mcp` with the default installer prefix |
| Windows | `zonus-mcp.exe` in the same folder as `zonus.exe` |

The client launches the bridge over stdio. The bridge discovers and authenticates to Zonus using the
local settings folder. If you launch Zonus with a custom `ZONUS_SETTINGS_DIR`, set the same variable
for the bridge in your MCP client.

## Claude Code

Register the server for your user account, substituting the path to your copy.

```sh
claude mcp add --transport stdio --scope user zonus -- /Applications/Zonus.app/Contents/MacOS/zonus-mcp
```

With a custom settings folder, add `--env ZONUS_SETTINGS_DIR=/absolute/path/to/settings` before the
server name. Inside Claude Code, use `/mcp` to check the connection. See the [Claude Code MCP setup guide](https://code.claude.com/docs/en/mcp#option-3-add-a-local-stdio-server).

## Claude Desktop

Open **Settings > Developer > Edit Config** and add `zonus` to the `mcpServers` object.

```json
{
  "mcpServers": {
    "zonus": {
      "command": "/Applications/Zonus.app/Contents/MacOS/zonus-mcp",
      "args": []
    }
  }
}
```

On Windows, use an absolute path such as `C:\\Apps\\Zonus\\zonus-mcp.exe` in the JSON string. With a custom
settings folder, add an `env` object containing `ZONUS_SETTINGS_DIR` to the `zonus` entry. Fully quit and
reopen Claude Desktop after editing the config. See the [MCP guide to configuring Claude Desktop](https://py.sdk.modelcontextprotocol.io/get-started/real-host/#claude-desktop).

## First call

Ask the client to describe the open project or find a track's clips. Zonus provides these tools.

| Tool | What it returns |
| --- | --- |
| `list_tracks` | Track IDs and names in project order |
| `describe_project` | The timeline, folders, tracks, routing, FX trees and clips |
| `describe_track` | One track by ID with its routing, FX trees and clips |
| `describe_device` | One device by ID with parameter IDs, live values and ranges where available |
| `check_mix` | Configured paths to the master or hardware outputs, latched clipping, missing devices, empty extra FX trees, MIDI tracks with no instrument and muted tracks with sends |
| `find` | A case-insensitive substring search for a device, device parameter or clip name, or an exact track colour match |
| `list_device_types` | Every device and installed plug-in `insert_device` accepts, with its type ID, name and category. Pass `device_type_ids` to get the parameters of those built-in devices: range, default, unit and the names of a choice's values |
| `list_commands` | Command and macro IDs, names, categories, current key bindings and enablement |
| `history_summary` | The undo and redo steps in the open project, next action first |

Mix checks read the mixer's current clipping latches, from the meter tap selected in Zonus.
Play the section you want to check if those meters have not captured it. An empty FX tree is
reported only when it is enabled and is not the track's default insert chain, because it still
passes the unprocessed signal from its tap to its return. A MIDI track is reported when it has
clips but no running instrument and no MIDI output port. This check needs a running audio device.
A missing device can still report its saved parameters. For a hosted plug-in the saved values are
normalised and the live values and ranges use the plug-in's own units.

## Edit the tempo

| Tool | Arguments and effect |
| --- | --- |
| `detect_tempo`, `detect_bars`, `detect_beat_grid` | `clip_id` from an audio clip in `describe_project`. Runs the same analysis as Zonus's Analyze menu and writes the result in one undo step. |
| `align_bars` | `position` in seconds. Moves the nearest bar line onto that position. |
| `set_tempo_point` | `position` on the project beat grid, `bpm` from 1 to 1000, and `transition` of `ramp` or `jump` into the point. |
| `remove_tempo_point` | `position` on the project beat grid. Removes the points at that position. The first point stays. |
| `set_meter` | Zero-based `bar` and `signature` as a string such as `"7/8"`. Each component is 1–64. |
| `scale_tempo` | `range` and a positive `factor`. Multiplies BPM from the start up to, excluding, the end. |
| `ritardando` | `range` and `to_bpm` below the starting tempo. Replaces tempo points inside the range with a ramp down to the target at the end. A jump at the end and later points keep their values and transitions. |
| `follow_tempo` | `clip_id` and Boolean `on`. The audio clip keeps its musical length as the project tempo changes. |

Grid positions are counted in quarter notes and already include the offset set by Align Bars.
`describe_project` gives the tempo point positions in those units and reports each point's
incoming transition as `ramp_from_previous`. A ramp can end at the same beat as a jump, for example
at the edge of a scaled range. Use Edit > Undo in Zonus to reverse any tempo edit, including
automatic stretching of following clips. A completed detection with no clear result returns
`changed: false` and explains what it found in `notice`. Read the updated tempo and meter maps
with `describe_project`. If the project changes during analysis, run detection again on the
current clip.

## Markers and regions

| Tool | Arguments and effect |
| --- | --- |
| `add_marker` | `name` and `position` in seconds. Adds a point marker. |
| `add_region` | `name`, `start` and `end` in seconds. Adds a region whose end must be at least one sample after its start once both edges are rounded. |
| `list_regions` | Lists regions in start order, with `start_seconds`, `length_seconds` and `colour_argb`. Use `describe_project` to see point markers as well. |

Creation rounds positions to project samples and returns the stored marker or region. Each addition
has its own Edit > Undo step. Pass a range to `scale_tempo` or `ritardando` as
`{"start": 2, "end": 6}` in grid beats or as `{"region": "Chorus"}`. Region names are exact and
case-sensitive. If no region or multiple regions match, Zonus returns an error. Point markers
are excluded from the lookup. Zonus converts the named region's stored edges using the tempo
map in effect when the tool runs.

## Render audio

`render_audio` writes WAV files and returns their paths in `files`. This call exports one
track over the Chorus region.

```json
{
  "range": { "region": "Chorus" },
  "target": { "kind": "tracks", "track_ids": ["a535ab6e-1a35-487e-ad7a-63d6bb5c49f3"] }
}
```

Use track IDs from `list_tracks` or `describe_project`. For explicit timeline seconds, pass
`"range": {"start": 2.5, "end": 7}`. Omit `range` to render the whole project. Omit `target`
or pass `{"kind": "master"}` for the master mix. `tail_seconds` defaults to 0 and accepts up to
30 seconds. `bit_depth` accepts 16, 24 or 32 and defaults to 32-bit float.

A track file contains the track's post-fader audio at its own channel width, including any
children or sends received there. A track render ignores solo anywhere in the project, as a
freeze does, but a muted track renders silent. `{"kind": "stems"}` writes one WAV per top-level audio
track or folder. Each file contains that track's contribution to the master input in master
channel order. The stems share one render pass and follow the current mute and solo state.
Use 32-bit float to recombine stems without quantising each file. A unity master without effects
produces the sum of those contributions.

Zonus asks where to write the files, including in autonomous mode. Choose a file for the master
or one track, or a folder for multiple tracks or stems. Agent renders require new filenames.
In **File > Export Audio...**, **Selection** spans the selected arrangement clips and comps, and
**Region** uses the named region selected in the dialog.

## Measure audio

`measure` uses the same range syntax as `render_audio`. For example, use
`{"range":{"region":"Chorus"}}` to measure the master mix over a named region. Pass a `track_id`
from `list_tracks` for the post-fader output of a track or folder; like a track render, it
ignores solo. Omitting `range` measures the
whole project's span. The report includes the actual sample-aligned bounds, frame count, sample
rate and channel count. It measures the selected samples without an export tail.

| Report field | Meaning |
| --- | --- |
| `integrated_lufs` | Gated BS.1770 programme loudness over complete 400 ms windows. |
| `momentary_max_lufs`, `short_term_max_lufs` | Loudest complete 400 ms and 3 s windows, respectively. |
| `loudness_range_lu` | Spread between the 10th and 95th percentiles of gated 3 s windows. |
| `true_peak_dbtp`, `sample_peak_dbfs` | The highest level across channels, using 4× interpolation and original samples, respectively. |
| `crest_factor_db` | Sample peak relative to RMS averaged across channels. |
| `stereo_correlation` | Normalised left/right cross-product between −1 and +1 for stereo with signal in both channels. |
| `octave_bands` | Mean-square power averaged across channels in octave bands centred on powers of two around 1 kHz, from 15.625 Hz to 16 kHz, limited by Nyquist. |

Unavailable values are JSON `null`. Loudness uses mono or stereo channel weighting. Wider outputs
still report peaks, crest factor and octave bands. Silence has zero band power and no finite peak
level. This tool runs without a save dialog or WAV file. If the project changes while the analysis
is running, the call reports `project_changed`.

## Match master loudness

Call `match_loudness` with `target_lufs` and `max_true_peak` in dBTP. For example, this call
tries to bring the Chorus to −14 LUFS while keeping its measured true peak at or below −1 dBTP.

```json
{"target_lufs": -14, "max_true_peak": -1, "range": {"region": "Chorus"}}
```

Omit `range` to match the whole project. Ranges define what is **measured**. The resulting master
settings apply to the entire project. When the fader alone cannot reach both targets, the tool
can adjust Input Gain and Ceiling on a single active, fully wet, non-automated built-in Limiter
already on the master. The master fader must be available for manual adjustment.

The reply lists up to six measured `rounds`. Round zero contains the original settings.
`applied_round` identifies the settings retained and `stop` explains the outcome. A `matched`
result is within 0.2 LU and does not exceed the measured true-peak ceiling. If the target is out of
reach, the tool keeps the measured settings closest to the target among those at or below the
ceiling. When there is no measurable safe result, it retains the original settings. Any change
can be undone in one step.

For sound design, use `describe_device` to get a device's parameter IDs, then apply a change with
`set_param` and compare `measure` reports for the same range and output. Repeat with the next
parameter choice using the same measurement target.

## Create, import and save a project

| Tool | Arguments and effect |
| --- | --- |
| `new_project` | Opens an empty untitled project. If the current project has unsaved changes, save it first. |
| `import_audio` | Pass `paths`, a nonempty array of absolute paths to audio files on the machine running Zonus. Each file goes onto its own new track, in input order. All clips start at `position_seconds`, or at the playhead if omitted. |
| `save_project` | Pass `folder`, the absolute path of the project bundle itself, for example `/Users/me/Music/Band.zproj`. Its parent must exist. Use a new or empty folder, or the open project's own folder to update it. |

These tools run without a file chooser or confirmation dialog. Import returns `imported` entries
with the source `path`, `track_id` and `clip_id`, and `failures` with the source path and reason
for files it could not read. Successful files in the batch share one undo step. Saving writes the
project and its media and makes the chosen folder the destination of subsequent saves.

## Edit the project

| Area | Tools |
| --- | --- |
| Tracks | `add_track`, `rename_track`, `set_track_colour`, `move_track`, `group_tracks`, `delete_track`, `add_track_from_template` |
| Devices | `insert_device`, `replace_device`, `remove_device`, `move_device`, `set_device_bypass`, `set_param`, `set_params`, `load_device_file`, `save_preset`, `load_preset` |
| Mixer | `set_track_volume`, `set_track_pan`, `set_track_mute`, `set_track_solo`, `add_send`, `set_send`, `remove_send` |
| Clips | `normalize_clip`, `reverse_clip`, `quantize_clip`, `set_clip_fades`, `remove_clip_fades`, `split_clip`, `move_clip` |
| MIDI | `add_midi_clip`, `set_midi_notes` |
| Commands | `run_command`, `create_macro` |
| Several at once | `edit_batch` |

Use UUIDs from the read tools. Tools that create project objects return their UUIDs in
`created_ids`. Most editing replies report whether the project undo history changed. Each
successful project edit that changes the document can be undone in one step.

- Track rows are zero-based in project order, with the master at row 0. For a move, omit
  `parent_id` to move to the top level. Grouping takes tracks with the same parent and preserves
  their project order. Template names come from the Track menu's Insert Track from Template list.
- Mixer gain is linear, with 1 at unity and 0 at silence. Like the faders, track and send gain
  stop at about 1.995 (+6 dB). Pan runs from -1 to 1. Zonus refuses a track volume, pan or mute
  change while an automation lane in Read mode drives that control. The send tools
  address a track UUID or named hardware output bus. Supply `channels` from `describe_track`
  to address a specific mapping, or omit it for the default mapping.
- Use a type ID from `list_device_types` to insert a device, with `after_device_id` or
  `before_device_id` to place it, and `params` and `bypassed` to set it up in the same undo step. Use its instance UUID and the parameter
  ID and live range from `describe_device` to set a parameter. A device move names an anchor in
  the same FX tree. Preset saving uses the Zonus device's committed project settings. Project Undo can restore
  the device's previous settings after a save or load. The saved library file persists.
- Clip moves, splits and fades take seconds. Quantize uses the arrangement's current snap
  grid. A split returns the new right-hand clip UUID. MIDI creation instead uses 960 ticks per
  quarter note. Each note uses a source-relative `start_tick`, `length_ticks`, MIDI `pitch`,
  `velocity`, and `channel`. Replacing the list of notes preserves the clip window and
  non-note MIDI events.
- Use `list_commands` to choose an enabled command for `run_command`. Commands use Zonus's
  current selection and focus. A command that opens a dialog or starts a job continues through
  the normal app workflow. The reply acknowledges dispatch. `create_macro` stores its name and
  ordered command IDs in app settings and returns the new registry ID in `command_id`.
  Macro definitions are managed from Settings > Macros.

### Replace a device

`replace_device` puts one or more devices in the place of another, such as a plug-in that is not
installed. They take over its position and its bypass:

```json
{
  "device_id": "a535ab6e-1a35-487e-ad7a-63d6bb5c49f3",
  "devices": [
    { "device_type_id": "compressor", "params": { "threshold": -24, "ratio": 4 } },
    { "device_type_id": "gain", "params": { "gain": 0.5 } }
  ],
  "automation": [{ "from": "7", "to_device": 1, "to": "gain" }],
  "sidechains": [{ "from_input": 0, "to_device": 0, "to_input": 0 }]
}
```

`describe_device` lists the old device's automated parameters in `automation` and its `sidechains`.
What you do not map is removed, and `dropped` in the reply names it, along with settings of the old
slot such as its mix. Mapped points keep their value when both parameters use the same unit.
Otherwise they keep their relative place in the range, so check a curve carried from another
plug-in by ear.

### Load a file into a device

`load_device_file` takes a `device_id` and the absolute `path` of a file. IR Player takes an impulse
response in WAV or AIFF, including Apple's `.SDIR` files. The project stores the audio itself, so the
file can go away afterwards.

### Run several edits at once

`edit_batch` takes `edits`, a list of tool calls with their arguments beside `tool`:

```json
{
  "edits": [
    { "tool": "rename_track", "track_id": "0b7c…", "name": "Lead" },
    { "tool": "set_params", "device_id": "a535…", "values": { "threshold": -24, "ratio": 4 } },
    { "tool": "remove_device", "device_id": "91fe…" }
  ]
}
```

The batch is one undo step. If any edit is refused, none is made, and the error gives the position
of that edit, counted from 0. `results` in the reply follow the order of the edits. Zonus asks once
for all removals and replacements in the batch. An edit cannot use an ID that an earlier edit in the
same batch creates. A batch takes the track, device, mixer, clip and MIDI tools of the table above,
except `delete_track`, `add_track_from_template`, `save_preset`, `load_preset` and `normalize_clip`.

## Autonomous mode

Turn on **Autonomous mode** under **Settings > AI Assistance**, or choose **Allow for this session**
when Zonus asks to confirm an undoable deletion. The main window title shows when the mode is on.
Turning off the mode or the local agent endpoint, or quitting Zonus, ends the session.

While the local agent endpoint is on, the status bar shows its state:

| Status bar | Meaning |
| --- | --- |
| **Agent endpoint on** (grey dot) | The endpoint accepts calls. No agent has called in the last two minutes. |
| **Agent active** (blue dot) | An agent called with the token in the last two minutes, including the MCP handshake. |
| **… · deletions allowed** (orange dot) | Autonomous mode is on. Undoable deletions run without a confirmation. |

Each call opens its own connection, so Zonus cannot tell whether an MCP client is still connected
between calls. "Agent active" means a recent call, not an open connection.

| Action | Confirmation in Zonus |
| --- | --- |
| Reads, routine project edits, the dedicated project and audio import tools, and reviewed registry commands such as Add Track | Run immediately |
| Delete tracks, remove or replace a device, remove a send, a batch with any of these, and registry commands that delete clips, comps, markers, tempo points or warp markers | Ask while autonomous mode is off |
| Export a project, write a user preset, create a macro, or run a registry command outside the reviewed list (including registry Save commands) | Ask each time |

A macro inherits the strictest confirmation requirement of its expanded commands. While autonomous
mode is off, run track deletion directly so Zonus can show and confirm the exact tracks.

Use **Undo agent session** in AI Assistance to undo project edits back to the start of autonomous
mode, including any manual edits made after that point. Switching projects starts a new undo
checkpoint in the open project. If you undo past the checkpoint, it becomes unavailable. External
files and app settings are outside project undo.

## Connection issues

If Zonus is waiting for an agent confirmation, finish or cancel it before retrying a call that
reports `busy`. A running tempo analysis can also make the endpoint busy.

If the connection fails, check that Zonus is running with the endpoint on, then reconnect from the
client. If the bridge reports a protocol version mismatch, update the client's executable path to
the bridge packaged with the running copy of Zonus.
