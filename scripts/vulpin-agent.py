"""Local Vulpin v1 client. Each input line is one JSON request, with v=1 by default."""

import argparse
import json
import socket
import sys


def call(endpoint, request):
    if not isinstance(request, dict):
        raise ValueError("Expected a JSON object")
    body = json.dumps({"v": 1, **request}, ensure_ascii=False).encode("utf-8")
    if len(body) > 65536:
        raise ValueError("Request exceeds 64 KiB")
    with socket.socket(socket.AF_UNIX) as client:
        client.settimeout(30)
        client.connect(endpoint)
        client.sendall(body + b"\n")
        with client.makefile("rb") as stream:
            line = stream.readline(4 * 1024 * 1024 + 1)
            if not line.endswith(b"\n"):
                raise ValueError("Missing or incomplete Vulpin response")
            return json.loads(line)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("socket", help="Copy path in Vulpin's Delegate panel")
    parser.add_argument("request", nargs="?", help="One JSON object, otherwise read JSON lines")
    args = parser.parse_args()
    inputs = [args.request] if args.request is not None else sys.stdin
    for line in inputs:
        try:
            result = call(args.socket, json.loads(line))
        except (ValueError, OSError) as error:
            result = {"v": 1, "ok": False, "error": str(error)}
        print(json.dumps(result), flush=True)
        if args.request is not None and not result.get("ok"):
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
