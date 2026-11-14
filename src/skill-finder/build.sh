#!/bin/sh
# Run Cargo from the active crate, independently of the caller's working directory.
set -eu
cd "$(CDPATH= cd "$(dirname "$0")" && pwd)"
if [ "$#" -eq 0 ]; then set -- test; fi
exec cargo "$@"
