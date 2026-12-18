#!/usr/bin/env python3
"""Serves a playtest's tools over MCP on stdin and stdout, so a Claude Code
session can play a map as a person would: tools/play.py's requests, plus
report for findings. docs/playtesting.md says how a run goes and what it
leaves."""

import json
import sys
import traceback

from session import TOOLS, Run, play

SERVER = {"name": "playtest", "version": "1"}
INSTRUCTIONS = (
    "Plays a map as a person would, paused while you think: start a map, look, act, wait, "
    "and report what a playtester would tell its makers. Only what a player has is offered."
)


def answer(run, message):
    """The reply to a JSON-RPC message, or None for a notification."""
    method, id = message.get("method"), message.get("id")
    params = message.get("params") or {}
    if id is None:
        return None
    if method == "initialize":
        result = {"protocolVersion": params.get("protocolVersion", "2025-06-18"),
                  "capabilities": {"tools": {}}, "serverInfo": SERVER,
                  "instructions": INSTRUCTIONS}
    elif method == "ping":
        result = {}
    elif method == "tools/list":
        result = {"tools": [{"name": name, **t} for name, t in TOOLS.items()]}
    elif method == "tools/call":
        result = called(run, params.get("name"), params.get("arguments"))
    else:
        return {"jsonrpc": "2.0", "id": id,
                "error": {"code": -32601, "message": f"no method {method}"}}
    return {"jsonrpc": "2.0", "id": id, "result": result}


def called(run, name, args):
    """A tool's result: what it answered, or why it couldn't."""
    try:
        text, failed = json.dumps(run.call(name, args), separators=(",", ":")), False
    except (play.Failed, TypeError, ValueError) as e:
        text, failed = str(e), True
    except Exception:
        traceback.print_exc(file=sys.stderr)
        text, failed = f"the tool broke: {traceback.format_exc(limit=1)}", True
    return {"content": [{"type": "text", "text": text}], "isError": failed}


def serve(run, lines, out):
    for line in lines:
        if not line.strip():
            continue
        try:
            reply = answer(run, json.loads(line))
        except json.JSONDecodeError as e:
            reply = {"jsonrpc": "2.0", "id": None,
                     "error": {"code": -32700, "message": str(e)}}
        if reply is not None:
            print(json.dumps(reply), file=out, flush=True)


def main():
    run = Run()
    try:
        serve(run, sys.stdin, sys.stdout)
    finally:
        run.close()


if __name__ == "__main__":
    main()
