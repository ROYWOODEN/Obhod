import os
import sys

from proxy import __version__
from proxy.tg_ws_proxy import main


if __name__ == "__main__":
    print(f"Flowseal v{__version__}", flush=True)
    if sys.argv[1:] != ["--version"]:
        # Keep the MTProto secret out of the Windows process command line.
        secret = os.environ.pop("OBHOD_PROXY_SECRET", "")
        if len(secret) != 32:
            raise SystemExit("Obhod proxy secret missing or invalid")
        sys.argv.extend(("--secret", secret))
        main()
