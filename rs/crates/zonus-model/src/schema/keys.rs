//! The NAMES only: box types and property keys, with nothing that builds or reads a box (the port of
//! `ProjectSchemaKeys.h`). Kept apart so `boxtime`, which converts a box's stored seconds to
//! samples, can use the key names without depending on the builders.

// --- box type names ---
pub mod types {
    pub const ROOT: &str = "Root";
    pub const TRACK: &str = "Track";
    pub const AUDIO_CLIP: &str = "AudioClip";
    /// a clip whose media is notes, positioned in TICKS rather than samples
    pub const MIDI_CLIP: &str = "MidiClip";
    /// take region (comping)
    pub const COMP_GROUP: &str = "CompGroup";
    /// one FX insert (native device / hosted plugin)
    pub const DEVICE: &str = "Device";
    /// one FX tree on a track, anchored by a tap↔return pair
    pub const FX_TREE: &str = "FxTree";
    /// one automation envelope, held BY the box it automates
    pub const AUTOMATION: &str = "Automation";
}

// --- property keys ---
pub mod key {
    pub const NAME: &str = "name";
    /// LEGACY scalar BPM (migration-read); the tempo map below supersedes it
    pub const TEMPO: &str = "tempo";
    /// root: array of { beat:double, bpm:double } -- the tempo curve
    pub const TEMPO_POINTS: &str = "tempoPoints";
    /// root: array of { bar:int, num:int, den:int } -- the meter (time-signature) map
    pub const METER_POINTS: &str = "meterPoints";
    /// root: double -- rigid grid shift in quarter-note beats ("Align Bars to Playhead"); 0 = default
    pub const GRID_BEAT_OFFSET: &str = "gridBeatOffset";
    /// root: array of { start:int64, length:int64, name:String, colour:int } -- timeline markers (length 0) + regions (length > 0), sample-anchored
    pub const MARKERS: &str = "markers";
    // root: what the project knows about each media FILE, by media name -- copy or conversion, the
    // source's size, hash and rate, and the paths imported as it -- so importing a file it already
    // has reuses that media. A view property, pruned at save.
    pub const MEDIA_INDEX: &str = "mediaIndex";
    /// root: array of { file:String, sampleRate:double } -- per source-file media registry (clips join by `sourceFile`)
    pub const MEDIA_SOURCES: &str = "mediaSources";
    // RETIRED. The master bus is a flagged Track and its fader is that track's `gain`, like
    // every other strip. This key is read in exactly one place -- `ensureMasterTrack`, which
    // migrates it onto the master track it creates -- and written nowhere. Kept so a project
    // saved before the master track existed still opens with its fader where it was left.
    /// legacy root master gain: read on migration only
    pub const MASTER_GAIN: &str = "masterGain";
    /// root: int engine::PanLaw -- how pan maps to L/R (0 = 0 dB balance, project-wide, applies to track pan + sends)
    pub const PAN_LAW: &str = "panLaw";
    /// root: double -- length a NEW comp's boundary crossfade gets, ms
    pub const COMP_XFADE_MS: &str = "compXfadeMs";
    /// root: int engine::FadeCurve -- its shape, applied at every comp boundary
    pub const COMP_XFADE_CURVE: &str = "compXfadeCurve";
    // Portable LOGICAL bus layer (root): the set of I/O busses the project uses, by name + width.
    // Their physical device+channel binding is per-machine (model::AudioSettings), keyed by name --
    // so a project opened on another machine keeps the same busses and just needs local re-binding.
    /// root: array of { name:String, stereo:bool }
    pub const INPUT_BUS_LAYOUT: &str = "inputBusLayout";
    /// root: array of { name:String, stereo:bool }
    pub const OUTPUT_BUS_LAYOUT: &str = "outputBusLayout";
    /// root: String -- output bus the master routes to ("" = default 0/1)
    pub const MASTER_OUTPUT_BUS: &str = "masterOutputBus";
    // The metronome the PROJECT asks for. All five are ABSENT unless something set them, and
    // absent means "the user's own preference stands" -- which is what keeps opening a project
    // from quietly re-pitching somebody's click. REAPER keeps its whole metronome per project
    // (its config variables are literally `projmetro*`), so an imported session fills these in.
    /// root: double, linear
    pub const METRONOME_DOWNBEAT_LEVEL: &str = "metronomeDownbeatLevel";
    pub const METRONOME_BEAT_LEVEL: &str = "metronomeBeatLevel";
    /// root: double, Hz
    pub const METRONOME_DOWNBEAT_HZ: &str = "metronomeDownbeatHz";
    pub const METRONOME_BEAT_HZ: &str = "metronomeBeatHz";
    /// root: int, click length
    pub const METRONOME_TONE_MS: &str = "metronomeToneMs";
    // root: object { "7/8": "DBABABB" } -- the accent patterns THIS project plays instead of the
    // user's, per signature (model::PatternOverrides). Absent / void = the user's patterns.
    pub const METRONOME_PATTERNS: &str = "metronomePatterns";
    /// project nominal sample rate (root)
    pub const SAMPLE_RATE: &str = "sampleRate";

    // --- the same times in SECONDS: what the file AND the graph store (format 2 on). ----------
    //
    // A sample is a unit of the rate and the music is not, so a document written in samples means
    // a different moment the moment it is opened at another rate. These are the keys the graph
    // holds and the bundle reads and writes as they are; the sample-valued keys above are LEGACY,
    // read once from a version-1 file by ProjectTimeFormat. The runtime works in samples at the
    // engine's rate, through model::boxtime.
    //
    // Separate NAMES rather than the same key holding a different unit. One key that means
    // samples in one file and seconds in another is a trap that no version number can make safe
    // to read, and it makes a mixed file -- some fields migrated, some not -- unreadable rather
    // than merely old. With distinct names, "which unit is this in" is answered per field by
    // which key is present, and `startSample` never holds 1.7.
    /// <-> startSample
    pub const START_SEC: &str = "startSec";
    /// <-> lengthSamples
    pub const LENGTH_SEC: &str = "lengthSec";
    /// <-> offsetSamples
    pub const OFFSET_SEC: &str = "offsetSec";
    /// <-> loopLength
    pub const LOOP_LENGTH_SEC: &str = "loopLengthSec";
    /// <-> fadeInLen
    pub const FADE_IN_SEC: &str = "fadeInSec";
    /// <-> fadeOutLen
    pub const FADE_OUT_SEC: &str = "fadeOutSec";
    /// <-> xfade
    pub const XFADE_SEC: &str = "xfadeSec";
    /// <-> takeSlide
    pub const TAKE_SLIDE_SEC: &str = "takeSlideSec";
    /// <-> takeTrimL
    pub const TAKE_TRIM_L_SEC: &str = "takeTrimLSec";
    /// <-> takeTrimR
    pub const TAKE_TRIM_R_SEC: &str = "takeTrimRSec";
    /// <-> followOrigLen
    pub const FOLLOW_ORIG_LEN_SEC: &str = "followOrigLenSec";
    /// <-> viewLoopStart
    pub const VIEW_LOOP_START_SEC: &str = "viewLoopStartSec";
    /// <-> viewLoopEnd
    pub const VIEW_LOOP_END_SEC: &str = "viewLoopEndSec";
    /// 16/24/32 for recorded WAVs (root)
    pub const RECORD_BIT_DEPTH: &str = "recordBitDepth";
    /// array of track uuid strings
    pub const TRACKS: &str = "tracks";
    /// array of clip uuid strings
    pub const CLIPS: &str = "clips";
    /// LEGACY (tracks are unified now); not read or written -- harmless leftover in old .daw
    pub const TRACK_TYPE: &str = "trackType";
    pub const GAIN: &str = "gain";
    pub const PAN: &str = "pan";
    /// track: stereo width (M/S) 0=mono 1=normal 2=wide
    pub const WIDTH: &str = "width";
    pub const MUTED: &str = "muted";
    pub const SOLOED: &str = "soloed";
    /// track: bool -- never silenced by another track's solo
    pub const SOLO_SAFE: &str = "soloSafe";
    /// track: bool -- never rendered ahead, so what is turned on its devices is heard at once
    /// (Rust app only)
    pub const ALWAYS_LIVE: &str = "alwaysLive";
    /// track/audioClip/take: bool -- invert polarity (×-1)
    pub const PHASE_INVERT: &str = "phaseInvert";
    pub const ARMED: &str = "armed";
    pub const MONITORING: &str = "monitoring";
    /// packed ARGB int
    pub const COLOUR: &str = "colour";
    /// uuid string of the folder track, or empty = top-level
    pub const PARENT: &str = "parent";
    /// LEGACY (folder = derived from "has children" now); not read/written
    pub const IS_FOLDER: &str = "isFolder";
    /// track: bool, true = the master bus (exactly one per project)
    pub const IS_MASTER: &str = "isMaster";
    // Track groups (VCA). A VCA master is a Track flagged
    // `isVca` that carries NO audio: it controls its members' gain / mute / solo and nothing
    // passes through it. Membership lives on the MEMBER, not as a list on the master -- a member
    // has to know what controls it (that is what its strip draws), removal is then a scan rather
    // than a two-sided update that can go inconsistent, and it points the same way `parent` does.
    // Both keys are ABSENT by default, so every project saved before them loads bit-identically.
    /// track: bool -- this track is a VCA master (no signal path)
    pub const IS_VCA: &str = "isVca";
    /// track: array of uuid strings -- the VCA masters controlling this track
    pub const VCA_MASTERS: &str = "vcaMasters";
    /// bool, default true: feed parent/master (off = sends only)
    pub const MASTER_SEND: &str = "masterSend";
    /// track: how many channels it carries, 2..64, and where its output lands in the parent --
    /// the first parent channel (0-based) and how many of its channels (0 = as many as fit from
    /// there). All three ABSENT by default, meaning 2 and 0 / 0, so every project saved before
    /// them loads bit-identically.
    pub const CHANNELS: &str = "channels";
    pub const PARENT_CHANNEL: &str = "parentChannel";
    pub const PARENT_COUNT: &str = "parentCount";
    /// track: the first of ITS channels the parent feed carries (0-based).
    /// ABSENT = 0, the first, which is where every parent feed started before it existed.
    pub const PARENT_SRC_CHANNEL: &str = "parentSrcChannel";
    /// array of { target:uuid, gain:double, pre:bool, pan:double }
    pub const SENDS: &str = "sends";
    /// array of { bus:string, gain:double, pan:double, tap:int, mute:bool, phase:bool } -- track -> hardware output bus
    pub const HW_SENDS: &str = "hwSends";
    /// name of the input bus this track records from. "" = the default first channels, "(none)" = nothing. A NEW track is seeded "(none)"; ABSENT still reads as "" so every older project is unchanged
    pub const INPUT_BUS: &str = "inputBus";
    /// track: NAME of the live MIDI source feeding it. Absent = any input, which is what every project saved before this reads as; a NEW track is seeded "(none)" instead, so it takes nothing until asked. A NAME rather than an index: an index means nothing in a session reopened on another machine with different devices plugged in, and a name that is not present resolves to NO source rather than to the first one
    pub const MIDI_INPUT: &str = "midiInput";
    /// track: NAME of the MIDI output port its MIDI leaves on. ABSENT or "" = no output, which is where every track starts and what every project saved before this reads as -- sending to hardware is something you ask for, unlike an input, which listens to everything until narrowed. A NAME for the same reason as midiInput, and a port that is not present resolves to NO port rather than to the first one
    pub const MIDI_OUTPUT: &str = "midiOutput";
    /// track: 0 (or absent) = leave every message on the channel it was played on, 1..16 = force that channel. An external synth usually listens on one channel and the notes coming down a track carry whatever the keyboard sent
    pub const MIDI_OUTPUT_CHANNEL: &str = "midiOutputChannel";
    /// audioClip/take: where the audio CAME FROM (an import's original path, a recording's name) -- for the media pool and relink, never the link to the audio
    pub const SOURCE_FILE: &str = "sourceFile";
    // audioClip/take: the name of the file in the project's media/ holding its audio -- THE link
    // from a clip to what it plays, given when the media comes into being, shared by every clip on
    // the same audio. Resolved by model::MediaLibrary.
    pub const MEDIA: &str = "media";
    /// audioClip: LEGACY per-clip original rate (Hz); superseded by the root mediaSources registry -- only read/propagated for old projects
    pub const SOURCE_SAMPLE_RATE: &str = "sourceSampleRate";
    /// track: bool - play the offline-rendered freeze cache instead of the clips + FX chain
    pub const FROZEN: &str = "frozen";
    /// track lane height in px (UI; non-undoable view prop)
    pub const HEIGHT_PX: &str = "heightPx";
    // Per-view visibility (UI; non-undoable view props). Absent = visible, so every project saved
    // before this feature reads exactly as it did.
    pub const HIDDEN_IN_ARRANGEMENT: &str = "hiddenInArrangement";
    pub const HIDDEN_IN_MIXER: &str = "hiddenInMixer";
    /// strip width px; absent/0 = the skin's default
    pub const MIXER_WIDTH: &str = "mixerWidth";
    // Named track layouts (root, view props). Absent = the project has none and every view reads
    // the default layout, which IS the project.
    /// array of model::layouts::Layout
    pub const TRACK_LAYOUTS: &str = "trackLayouts";
    /// "" = the default layout
    pub const ACTIVE_LAYOUT_MIXER: &str = "activeLayoutMixer";
    pub const ACTIVE_LAYOUT_ARRANGE: &str = "activeLayoutArrange";
    /// folder display: 0=expanded 1=small-children 2=collapsed (UI view prop)
    pub const FOLDER_COLLAPSE: &str = "folderCollapse";

    // --- comping ---
    /// track: array of compGroup uuids
    pub const COMP_GROUPS: &str = "compGroups";
    /// compGroup: take index used when comp is empty
    pub const ACTIVE_TAKE: &str = "activeTake";
    /// compGroup: array of take (audioClip) uuids
    pub const TAKES: &str = "takes";
    /// compGroup: array of { from, to, take } (LEGACY single comp; migrated to `comps`)
    pub const COMP: &str = "comp";
    /// compGroup: array of { name, comp:[{from,to,take}], xfade } (A/B/C)
    pub const COMPS: &str = "comps";
    /// compGroup: index of the audible comp within `comps`
    pub const ACTIVE_COMP: &str = "activeComp";
    /// compGroup: take folder open in the UI (bool; view prop)
    pub const COMP_EXPANDED: &str = "compExpanded";
    /// compGroup: per-comp take-row height px (0 = app-wide default; undoable, so resize-all is one step)
    pub const TAKE_ROW_H: &str = "takeRowH";
    /// audioClip: FadeCurve int
    pub const FADE_IN_CURVE: &str = "fadeInCurve";
    /// audioClip: FadeCurve int
    pub const FADE_OUT_CURVE: &str = "fadeOutCurve";
    /// audioClip: fade-in is an auto-crossfade (clear when no overlap)
    pub const FADE_IN_XFADE: &str = "fadeInXfade";
    /// audioClip: fade-out is an auto-crossfade
    pub const FADE_OUT_XFADE: &str = "fadeOutXfade";
    /// audioClip: play the window backwards (C-5)
    pub const REVERSED: &str = "reversed";
    /// audioClip: repeat the source to fill the window (C-6)
    pub const LOOP_ENABLED: &str = "loopEnabled";
    /// audioClip (Rust only, the person's decision of 2026-10-27): the part of the source a loop
    /// repeats, set when the loop is switched on -- the window as it was then. `loopStartSec` is
    /// where it begins in the source and `loopUnitSec` its length, measured from it. Absent, or a
    /// unit of 0, is C++'s loop: the source from the clip's head to its end. Seconds only: no
    /// version-1 file ever had them.
    pub const LOOP_START_SEC: &str = "loopStartSec";
    pub const LOOP_UNIT_SEC: &str = "loopUnitSec";
    /// audioClip (track clips and takes): which of the source's channels the clip plays --
    /// engine::AudioClip::ChannelMode as an int (0 normal, 1 downmix, 2 single, 3 pair) -- and
    /// `channelIndex`, the first source channel a single or pair mode reads, 0-based.
    /// ABSENT by default, and absent means normal, so every older project loads bit-identically.
    pub const CHANNEL_MODE: &str = "channelMode";
    pub const CHANNEL_INDEX: &str = "channelIndex";
    /// midiClip: the loop UNIT in ticks, 0 = not looped. An audio clip loops its source, whose
    /// length is a fact about the file; a MIDI clip has no such length, so the unit is captured
    /// from the window when looping is switched on. `loopEnabled` is written beside it for a
    /// reader that only wants the boolean.
    pub const LOOP_LENGTH_TICKS: &str = "loopLengthTicks";
    /// midiClip: fade lengths in TICKS. Their own names, because a MIDI clip's fades are not in
    /// the same unit as an audio clip's and for a long time they shared its keys -- so a
    /// document-wide conversion of `fadeInLen` from samples to seconds was quietly dividing a
    /// tick count by the sample rate. It round-tripped at one rate, which is why nothing caught
    /// it, and would have scaled a MIDI fade by the ratio at any other.
    pub const FADE_IN_TICKS: &str = "fadeInTicks";
    pub const FADE_OUT_TICKS: &str = "fadeOutTicks";
    /// audioClip: TS-2 time-stretch, output length / input length; 1.0 = none. ABSENT by default, so older projects load bit-identically
    pub const STRETCH_RATIO: &str = "stretchRatio";
    /// audioClip: the clip's OWN tempo (BPM); 0 = unknown. What "stretch to tempo" needs and cannot guess
    pub const CLIP_TEMPO: &str = "clipTempo";
    /// audioClip: TS-3 -- the clip's musical length in quarter-note beats, captured when follow-tempo was switched on. What it holds constant; needs no clip tempo at all
    pub const FOLLOW_BEATS: &str = "followBeats";
    /// audioClip: TS-3 -- re-derive stretchRatio from the tempo map whenever it (or the clip) moves
    pub const FOLLOW_TEMPO: &str = "followTempo";
    /// audioClip: TS-4 -- pitch shift in SEMITONES (fractional = cents); 0 = none. Independent of stretchRatio: it never changes the length
    pub const TRANSPOSE: &str = "transpose";
    /// audioClip: TS-4 -- hold the formants still while the pitch moves (what stops a transposed voice sounding like a chipmunk)
    pub const PRESERVE_FORMANTS: &str = "preserveFormants";
    /// audioClip: array of { src:int64, dst:int64 } -- pins a source sample to an output sample, so the stretch VARIES across the clip. Absent by default
    pub const WARP_MARKERS: &str = "warpMarkers";
    /// root: render stretches with the cheap engine while working, the good one on export/freeze. Absent = off, which keeps what you hear identical to what you export
    pub const DRAFT_STRETCH_WHILE_EDITING: &str = "draftStretchWhileEditing";
    /// root: stream through R3 instead of R2. ABSENT = OFF -- measured at ~5x the audio-thread cost and twice the re-prime silence, so it is a choice a small session can afford and a large one cannot. Persisted, NOT undoable
    pub const REALTIME_STRETCH_FINER: &str = "realtimeStretchFiner";
    /// root: keep rendered stretches in the bundle (renders/). ABSENT = ON: it is what stops opening a project re-rendering everything. Costs disk -- a five-minute stereo clip is ~118 MB -- so it is a trade the project can decline. Persisted, NOT undoable
    pub const CACHE_STRETCH_RENDERS: &str = "cacheStretchRenders";
    /// root: TS-3 -- stretch clips per block instead of re-rendering them. ABSENT = ON: a bend can be streamed now, so re-rendering is the slow answer to the common case. A performance trade, so persisted but NOT undoable
    pub const FOLLOW_TEMPO_REALTIME: &str = "followTempoRealtime";
    // --- MIDI clip (0.8). Everything is in TICKS (960 per quarter note, engine::kPpqn): a note
    //     stored at a sample position moves to the wrong place the moment the tempo changes, and
    //     unlike audio a note cannot be stretched to follow a tempo, only re-placed.
    /// midiClip: where the clip sits on the timeline
    pub const TIMELINE_TICK: &str = "timelineTick";
    /// midiClip: first visible tick WITHIN the note list (trimming hides, it does not delete)
    pub const WINDOW_OFFSET_TICK: &str = "windowOffsetTick";
    /// midiClip: how much of it is visible
    pub const WINDOW_LENGTH_TICK: &str = "windowLengthTick";
    /// track: child ids of its MidiClip boxes. A SEPARATE list from `clips`, mirroring Track holding two vectors: an audio clip and a MIDI clip share almost nothing at render time, and one list would make every loop over clips ask which kind it is holding
    pub const MIDI_CLIPS: &str = "midiClips";
    /// midiClip: array of { t:int64 start, len:int64, n:int note, v:int velocity, ch:int } -- a note is ONE object with a length, never a separate on and off
    pub const NOTES: &str = "notes";
    /// midiClip: array of { t:int64, type:"cc"|"bend"|"prog"|"chpress"|"polypress", ch:int, a:int, b:int } - everything that is NOT a note. The type is a NAME, because an integer is a promise nobody ever reorders the enum
    pub const EVENTS: &str = "events";
    /// audioClip/take: 0 = unrated, 1 = starred (take-folder favourite)
    pub const RATING: &str = "rating";
    // take in-lane edits, as deltas from the fresh (untrimmed) take at the region start (all default 0):
    /// take: which lane (row) it lives on (multi-clip lanes)
    pub const TAKE_LANE: &str = "takeLane";
    // Follow-tempo for a COMP. The switch is on the result; the takes carry the anchors, because a
    // tempo that bends inside the region moves each of them by a different amount.
    /// compGroup/take: where it begins on the grid, captured at switch-on. Absolute, so repeated tempo edits cannot accumulate drift
    pub const FOLLOW_START_BEAT: &str = "followStartBeat";
    // (audioClip also reuses `muted` for clip-mute and `colour` for a per-clip colour override, C-5)

    // --- FX inserts (box-backed; undoable + automatable) ---
    // `fx` and `fxTree` live on an **FxTree box**, not on the track: a track holds several trees
    // and each one has its own insert section and its own layout. See key::fxTrees.
    /// FxTree: array of Device box uuids (flat order = FxGraph index)
    pub const FX: &str = "fx";
    /// FxTree: layout var (serial/parallel; device leaves carry a Device box-id)
    pub const FX_TREE: &str = "fxTree";

    // --- FX trees (the tap↔return model) ---
    /// track: array of FxTree box uuids; [0] is the default tree
    pub const FX_TREES: &str = "fxTrees";
    /// FxTree: Track::PathPoint the tree draws its input from
    pub const TAP: &str = "tap";
    /// FxTree: Track::PathPoint its output re-enters at (never < tap)
    pub const RET: &str = "return";
    /// FxTree: the whole tree on/off (absent = on)
    pub const TREE_ENABLED: &str = "enabled";
    /// FxTree: output gain where it returns (1 = fully wet)
    pub const WET: &str = "wet";
    /// track: whole insert section bypassed
    pub const FX_CHAIN_BYPASS: &str = "fxChainBypass";
    /// device: native registry id (DeviceFactory); empty for a hosted plugin
    pub const DEVICE_ID: &str = "deviceId";
    /// device: the hosted plug-in, as `plugin::PluginRef` writes it; absent for a native device
    pub const PLUGIN: &str = "plugin";
    /// device: its state as named base64 parts (`plugin::DeviceState`): a hosted plug-in's whole one,
    /// what a native device keeps beyond its parameters. ABSENT = none
    pub const PLUGIN_STATE: &str = "state";
    /// device: a fresh id for every undoable edit of `state` (a file loaded into the device); absent
    /// when there was none. `state` also follows the running device as view state, so its value alone
    /// does not say that a running instance has to be made again from it. This does.
    pub const STATE_EDIT: &str = "stateEdit";
    /// An imported plug-in's chunk in the source DAW's own form (a REAPER `<VST …>` chunk), kept so
    /// its settings can be converted later without importing again.
    pub const REAPER_STATE: &str = "reaperState";
    /// device: wet/dry mix (1 = fully wet)
    pub const MIX: &str = "mix";
    /// device: per-block bypass (device reuses muted/soloed too)
    pub const BYPASS: &str = "bypass";
    /// device: the first track channel it processes on a track wider than it (0-based). ABSENT = 0.
    pub const CHANNEL_OFFSET: &str = "channelOffset";
    /// device: how many track channels it works on -- engine::kAllChannels (-1) for the whole
    /// track, n for n from channelOffset. ABSENT = 0: its window
    /// of two, as every device had.
    pub const CHANNEL_COUNT: &str = "channelCount";
    /// device: it writes ALL its output buses, end to end on the track -- a multi-output instrument.
    /// ABSENT = false: the main out alone, as every device did.
    pub const ALL_OUTPUTS: &str = "allOutputs";
    /// device: mute the DRY half of its wet/dry blend, so mix becomes a wet LEVEL - what a parallel branch needs
    pub const DRY_MUTE: &str = "dryMute";
    /// device: one "param.<id>" property per APVTS parameter (real value)
    pub const PARAM_PREFIX: &str = "param.";
    /// device: Track::SendTap of the sidechain feed (absent = pre-fader)
    pub const SIDECHAIN_TAP: &str = "sidechainTap";
    /// device: box-id of the track feeding its sidechain ("" = none)
    pub const SIDECHAIN_SRC: &str = "sidechainSource";
    /// A device may take several sidechain feeds (a dynamic EQ takes one per band). Input 0 keeps
    /// the plain key, so every project saved before that stays exactly as it was; the rest are
    /// suffixed with the input index.
    pub fn sidechain_src_for(input: i32) -> String {
        if input > 0 {
            format!("{SIDECHAIN_SRC}{input}")
        } else {
            SIDECHAIN_SRC.to_string()
        }
    }
    pub fn sidechain_tap_for(input: i32) -> String {
        if input > 0 {
            format!("{SIDECHAIN_TAP}{input}")
        } else {
            SIDECHAIN_TAP.to_string()
        }
    }
    /// device: name of the last-applied factory preset (display + undo)
    pub const PRESET_NAME: &str = "presetName";
    // How this plug-in looks in a MIXER insert slot. Per device, because that is the whole point:
    // a compressor earns a tall curve where a gain plug-in earns one bar, on the same track.
    // View state, so written non-undoably (see Project::setEffectMixerPreview) -- resizing a
    // preview is not an edit anybody wants back in their undo history, but it is something they
    // want the project to remember.
    /// device: preview height in px (0 = shut)
    pub const VIEW_MIX_PREVIEW_H: &str = "viewMixPreviewH";
    /// device: draw its mini graph in the strip
    pub const VIEW_MIX_GRAPH_ON: &str = "viewMixGraphOn";

    // --- automation (0.9) ---
    // An envelope is a child of **the box it automates**, not an entry in a list on the track.
    // That is what makes moving a device carry its automation, deleting it delete its automation
    // and undo bring both back -- there is no target reference, because the parent IS the target.
    // The cost is that a track's lanes are gathered by walking the track, its trees and its
    // devices; the benefit is that no lane can ever point at a box that is not there.
    //
    // ABSENT by default on every box, so a project saved before automation existed loads
    // bit-identically -- the VCA lesson, and it is pinned by a test rather than intended.
    /// ANY box: array of Automation box uuids
    pub const AUTOMATION: &str = "automation";
    /// Automation: the property ON THE PARENT this envelope drives ("gain", "param.cutoff")
    pub const AUTO_KEY: &str = "autoKey";
    /// Automation: array of { pos:int64, value:double, curve:int, tension:double } sorted by pos
    pub const AUTO_POINTS: &str = "points";
    /// Automation: absent = on. Off = the envelope is ignored and the parent's own value stands
    pub const AUTO_ENABLED: &str = "autoEnabled";
    /// Automation: model::AutoMode - read / touch / latch / write. Persisted, NOT undoable: which way a lane is armed is a fact about the session, like which stretch engine plays
    pub const AUTO_MODE: &str = "autoMode";
    /// Automation: which incoming controller WRITES this lane (0..127, absent = none). Persisted and undoable: it is a decision about the project, like a lane's colour
    pub const AUTO_SOURCE_CC: &str = "autoSourceCc";
    /// Automation: lane height px (view prop; 0/absent = the default)
    pub const VIEW_LANE_H: &str = "viewLaneH";
    /// Automation: is its lane shown (view prop; absent = shown)
    pub const VIEW_LANE_VISIBLE: &str = "viewLaneVisible";
    /// Automation: draw OVER the track's own lane (on the clips) instead of in a lane of its own below (view prop; absent = its own lane)
    pub const VIEW_LANE_IN_TRACK: &str = "viewLaneInTrack";

    // --- per-project view-state (root box; non-undoable, persisted) ---
    /// boxId of the selected track ("" = none)
    pub const VIEW_SELECTED_TRACK: &str = "viewSelectedTrack";
    /// horizontal zoom factor (U-B)
    pub const VIEW_ZOOM_X: &str = "viewZoomX";
    /// vertical zoom factor (U-B)
    pub const VIEW_ZOOM_Y: &str = "viewZoomY";
    /// horizontal scroll offset (U-B)
    pub const VIEW_SCROLL_X: &str = "viewScrollX";
    /// draw waveforms folded to mono (else per-channel/stereo)
    pub const VIEW_WAVEFORM_MONO: &str = "viewWaveformMono";
    // How waveforms are drawn: "plain" | "coloured" | "spectrogram". On the ROOT the project's mode
    // (absent = plain); on a CLIP box that clip's own, which wins (absent = follow the project).
    // A view property in both places.
    pub const VIEW_WAVEFORM_DISPLAY: &str = "viewWaveformDisplay";
    // Which part of the spectrum a clip's spectrogram shows: "full" | "low" | "speech" (absent =
    // full). A view property on the clip box.
    pub const VIEW_SPECTROGRAM_RANGE: &str = "viewSpectrogramRange";
    // The frequencies a coloured waveform spreads its colours over, as "loHz-hiHz" ("30-16000").
    // On a TRACK box the track's (absent = full); on a CLIP box that clip's own, which wins
    // (absent = follow its track). A view property in both places (spectral-waveforms-design §3.5).
    pub const VIEW_COLOUR_RANGE: &str = "viewColourRange";
    // The colours a coloured waveform uses, as "lowHue highHue brightness" ("0 270 even"; the
    // brightness "even" | "rising"). On the ROOT the project's (absent = Rainbow, even); on a
    // TRACK box the track's and on a CLIP box the clip's, each winning over the one above it
    // (absent = follow it). A view property in all three places (spectral-waveforms-design §3.6).
    pub const VIEW_COLOUR_HUES: &str = "viewColourHues";
    /// the master's lane at the top of the arrangement (absent = hidden)
    pub const VIEW_SHOW_MASTER_LANE: &str = "viewShowMasterLane";
    /// loop/cycle enabled
    pub const VIEW_LOOP_ENABLED: &str = "viewLoopEnabled";
    // The punch region (the timeline span within which recording writes), saved with the project as
    // the loop region is -- in seconds, edges both positions (box-graph-phase3 §7).
    pub const VIEW_PUNCH_IN_SEC: &str = "viewPunchInSec";
    pub const VIEW_PUNCH_OUT_SEC: &str = "viewPunchOutSec";
    pub const VIEW_PUNCH_ENABLED: &str = "viewPunchEnabled";
}
