#!/usr/bin/env python3
"""The state of a built-in device for an oracle script: the JSON of `docs/project-format.md` as the
base64 a project keeps under `state.data`.

    make-device-state.py <device id> '<param id>=<value>'... ['<name>:=<JSON>'...]

`name:=JSON` puts something under `extra`, such as `model:="plexi"`."""
import base64
import json
import sys


def main(argv):
    parameters, extra = {}, {}
    for word in argv[1:]:
        name, _, value = word.partition("=")
        if name.endswith(":"):
            extra[name[:-1]] = json.loads(value)
        else:
            parameters[name] = float(value)
    state = {"format": "zonus-device-state", "version": 1, "device": argv[0], "parameters": parameters, "extra": extra}
    print(base64.b64encode(json.dumps(state, separators=(",", ":")).encode()).decode())


if __name__ == "__main__":
    main(sys.argv[1:])
