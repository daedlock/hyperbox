#!/bin/sh
# Moves the scanned pages into one folder per month.
set -eu
for page in scan-*.pdf; do
    month=$(date -r "$page" +%Y-%m)
    mkdir -p "$month"
    mv "$page" "$month/"
done
