#!/usr/bin/env bash
# Runs something without the rights of an administrator. The runners for Windows
# have them for everything, and Punch gives nobody a terminal then.
#
#   as-normal-user.sh node test/pair.ts ...
set -euo pipefail
folder=$(mktemp -d)
{
  echo '@echo off'
  echo "cd /d \"$(cygpath -w "$PWD")\""
  printf '"%s"' "$(cygpath -w "$(command -v "$1")")"
  printf ' "%s"' "${@:2}"
  echo " >\"$(cygpath -w "$folder/said")\" 2>&1"
  echo "echo %errorlevel% >\"$(cygpath -w "$folder/code")\""
} >"$folder/run.cmd"
MSYS2_ARG_CONV_EXCL='*' runas /trustlevel:0x20000 "cmd /c $(cygpath -w "$folder/run.cmd")"
for _ in $(seq 600); do
  [ -s "$folder/code" ] && break
  sleep 1
done
cat "$folder/said"
[ -s "$folder/code" ] || { echo "it took too long" >&2; exit 1; }
exit "$(tr -dc 0-9 <"$folder/code")"
