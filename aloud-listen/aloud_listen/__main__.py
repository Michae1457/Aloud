from __future__ import annotations

import argparse
from pathlib import Path

from .api import serve


def main() -> None:
    parser = argparse.ArgumentParser(description="Aloud listen module (/v1/listen)")
    parser.add_argument("--db", default="data/listen.db")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8787)
    args = parser.parse_args()
    server = serve(Path(args.db), args.host, args.port)
    print(f"aloud-listen on http://{args.host}:{args.port}  db={args.db}")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        server.shutdown()


if __name__ == "__main__":
    main()
