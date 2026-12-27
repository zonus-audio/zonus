# Vendored crates

## `zbus` 5.19.0 (MIT, `zbus/LICENSE`)

The D-Bus client of the Linux build: AccessKit's screen reader support and zonus-ui's reading of the
system's light or dark appearance. Unchanged from crates.io except for the fix below, marked
`ZONUS PATCH`, and left without its tests, benchmarks and examples. It is used through
`[patch.crates-io]` in `rs/Cargo.toml`.

**The defect** ([RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724)). A message
with a header field or a flag that zbus does not know ends the reading of the connection, so any
program of the same session can cut Zonus off from the bus until it is started again. The D-Bus
specification asks for both to be ignored. zbus 6.9.0 has the fix; AccessKit and atspi still need
zbus 5, whose branch has none (looked up 2026-12-27).

**The fix**, after upstream's (z-galaxy/zbus pull request 2251), in `zbus/src/message/`:

- `field_code.rs`, `fields.rs`: a field with an unknown code is left out; the code 0 stays an error.
- `skip.rs` (new): the value of such a field is read past whatever its type. zvariant 5 fails at the
  handle of a file descriptor that did not come with the message.
- `header.rs`: unknown flags are dropped.

**Proof.** `tools/checks/tests/zbus_patch.rs` fails with the crates.io copy and passes with this one.

**When it goes.** Drop this copy, the `[patch]` entry and the test once `accesskit_unix` and `atspi`
use zbus 6.9 or later. Until then **`cargo deny` does not see advisories for zbus here**: it checks
crates from a registry, not a local copy. Look zbus up in RustSec before a release.
