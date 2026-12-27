# Security

## Reporting a vulnerability

Please report a vulnerability privately, not in a public issue: on the repository's **Security** tab,
choose **Report a vulnerability**
([direct link](https://github.com/zonus-audio/zonus/security/advisories/new)).

Describe what an attacker could do, how to reproduce it, and the version or commit and the operating
system you saw it on. A small file that shows the problem helps.

Zonus is developed by one person in their free time, so there is no guaranteed response time. Please
allow time for a fix before you publish the details.

## Supported versions

Only the newest code on `main` gets security fixes for now. Once there are releases, the newest
release will get them too.

## What counts

Especially worth reporting:

- a project, audio, MIDI, preset or imported session file that runs code, or writes outside the
  project's folder, when it is opened,
- another user or program without permission reaching the local endpoint that lets an AI agent control
  the app,
- anything that sends data out of the computer without being asked to.

A plug-in runs with the same rights as Zonus itself, so a harmful plug-in the user installed is not a
vulnerability in Zonus.
