# The project format, version 4

*Status: approved 2026-12-23, built as described here.*

This document defines what a Zonus project holds on disk. Another program should be able to read a
project from this text alone. The meaning of each box property lives in `zonus-model/src/schema/`.

## Principles

1. Plain, standard building blocks: JSON (RFC 8259), base64 (RFC 4648), SHA-256, WAV and RF64.
2. A value survives saving and loading unchanged, down to the last bit.
3. A project can move to another folder, computer or operating system. It holds no absolute path;
   the one exception is in the state of an LV2 plug-in (*State* below).
4. A file that this build does not understand is refused with a reason, before anything is loaded.

## Containers

| Container | What it is |
|---|---|
| `<name>.zproj/` | a folder; the primary form |
| `<name>.zonus` | a zip of the same layout; WAV files are stored, everything else is deflated |

```
project.json            the document
project.history.json    undo and redo; absent when there is nothing to undo or redo
media/                  audio the project owns
peaks/                  waveform caches; may be deleted
freeze/                 frozen tracks
renders/                rendered stretches; may be deleted
```

The single-file `.daw` form is gone.

## JSON text

- UTF-8 without a byte order mark. Lines end in `\n`, on every system. Indented by two spaces.
- An object's names are unique. A file that repeats one is refused.
- A number without a point and exponent is an integer and must fit 64 signed bits. Any other number is
  a double.
- A double is written as the shortest decimal text that reads back to the same bits, always with a
  point or an exponent: `48000.0`, `0.1`, `1e-7`. Reading rounds correctly to the nearest double.
- NaN and infinities are never stored.
- Arrays and objects nest at most 512 deep. A file that goes deeper is refused.

## `project.json`

```json
{
  "format": "zonus-project",
  "formatVersion": 4,
  "writtenBy": "1.0.0",
  "sampleRate": 48000.0,
  "graph": {
    "boxes": [
      { "id": "2204482615df4643925e3f1dc6aeec06", "type": "Track", "props": { "name": "Bass" } }
    ]
  }
}
```

- `sampleRate` is the rate of the session that saved the file. Times in the graph are in seconds and do
  not depend on it.
- `writtenBy` is information for people. No reader decides anything by it.
- Boxes are ordered by `id` and properties by name, so that two saves of one project compare well.
- An array of box IDs is a relation between boxes.

**Versions.** `formatVersion` rises when an older reader would misread or lose something. A reader
refuses a higher version, and every version below 4 with a message that names the last Zonus release
able to open it. A property a reader does not know is kept and saved again.

## Devices and plug-ins

A `Device` box holds either `deviceId` (a built-in device) or `plugin` (a hosted one).

```json
"plugin": {
  "format": "vst3",
  "id": "5653544761696E7A6F6E757367616964",
  "name": "Gain",
  "vendor": "Example",
  "version": "1.2.0"
}
```

| `format` | `id` |
|---|---|
| `clap` | the CLAP plug-in ID |
| `vst3` | the class ID, 32 upper-case hexadecimal digits in the order of its bytes on macOS and Linux |
| `au` | type, subtype and manufacturer: `aufx,gain,Exmp` |
| `lv2` | the plug-in's URI |
| `jsfx` | the file's path inside its effects folder, with `/` |
| `reaper` | an imported plug-in that no installed one was found for: REAPER's format and key, `<format>:<key>` |
| `logic` | the same from a Logic session, in Logic's words |

The last two name no plug-in that a host can open. Such a device is shown as missing and keeps its place.

`format` and `id` alone say which plug-in it is. If several installed files offer the same one, Zonus takes
the one with the same `version`, else the first in scan order. `name` and `vendor` are shown when the
plug-in is missing.

The reference deliberately holds no file path. It would break when a plug-in moves, and a shared project would
carry the names of the author's folders.

### State

`state` is an object of named parts. Each part is the base64 of bytes: standard alphabet, padded, no
line breaks. Absent when the device has no state to keep.

| Device | Parts |
|---|---|
| built-in | `data`: the document described below |
| CLAP | `data`: what the plug-in's state extension wrote |
| VST3 | `component` and, when the plug-in has one, `controller` |
| AU | `data`: the class info as a binary property list |
| LV2 | `data`: the state in Turtle, the LV2 standard's own form |
| JSFX | `sliders`: per slider its index (`u32`) and value (`f64`), little-endian; `data`: what `@serialize` wrote |

A part may be empty, which is not the same as a missing one: a JSFX effect needs both of its parts. A state
that does not fit this description is damaged. The device is then shown as missing, with the reason, and
its state is kept as it is.

An LV2 state names files. One inside the plug-in's own bundle is written by its path there. Any other,
such as a sample the person chose, keeps its absolute path: the plug-in would lose it otherwise. It is
found on another computer only at the same place.

Parameter values are kept beside the state as `param.<id>` properties, where automation finds them. When
both are present the parameters win.

### State of a built-in device

UTF-8 JSON by the rules above, without indentation:

```json
{"format":"zonus-device-state","version":1,"device":"irplayer","parameters":{"mix":0.5},"extra":{}}
```

- `parameters` holds plain values by parameter key. A key the device does not know is ignored; a missing
  one keeps its default.
- `extra` holds what a device keeps beyond its parameters. Each device documents its own names. The IR
  Player's `impulse` has `name`, `sampleRate` and `channels`, one base64 text of little-endian `f32`
  samples per channel.
- A state for another device, or of a higher version, is refused and the device says so.

This is also what a built-in device writes when another host saves it.

## `project.history.json`

```json
{
  "format": "zonus-history",
  "version": 2,
  "graphSha256": "9f86d081884c7d65…",
  "undo": [ [ { "op": "set", "box": "2204…", "key": "gain", "old": 1.0, "new": 0.5 } ] ],
  "redo": []
}
```

- Each stack is a list of transactions, oldest first, and a transaction is a list of operations.
- `set` changes one property. Without `old` the property did not exist before, without `new` it was
  removed.
- `create` and `delete` carry the whole box in `data`, in the form it has in `project.json`. They have
  no `box` of their own: the id is in `data`.
- A history with an operation that does not fit this description is ignored whole.
- `graphSha256` is the SHA-256, in lower-case hexadecimal, of the graph written by the JSON rules above
  without indentation or spaces. History that does not match the graph is ignored: applied to another
  document it would damage it silently.

## Other files of the user

| File | `format` | Holds devices |
|---|---|---|
| FX chain | `zonus-fx-chain`, `version` 3 | in the form above |
| Track template | `zonus-track-template`, `version` 2 | in the form above |
| Recovery record | `zonus-recovery`, `version` 2 | no |

Older ones are refused with the same kind of message as a project. The lists of chains and templates leave
such a file out, so there the message goes to the error output. `settings.json`, `ui.json`,
`keymap.json` and `midicontrol.json` keep their names and values and stay readable.

## Audio files

WAV with 16 or 24-bit integers or 32-bit floats, and RF64 above 4 GB. Chunk order and padding are not
part of this format; a reader must accept any valid order.

## For the implementation

- `serde_json` already is a dependency of the app and the SDK. By default its parser may miss the
  nearest double by one bit, so the feature `float_roundtrip` is required, with a test over random bit
  patterns.
- Freezes and rendered stretches made by version 3 are not taken over. Their keys must not depend on the
  JSON text.
- The version is checked before `graph` is looked at.
