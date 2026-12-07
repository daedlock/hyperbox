#!/usr/bin/env bash
# Deploy the image host to the owner's Cloudflare account, with the same wrangler sign-in home as
# the booking service (~/.hyperbox-cf), so other wrangler sign-ins on this machine stay as they are.
#   ./deploy.sh            deploy
#   ./deploy.sh bucket     make the R2 bucket (once)
#   ./deploy.sh <args>     any other wrangler command
set -euo pipefail
cd "$(dirname "$0")"

CF_HOME="${HYPERBOX_CF_HOME:-$HOME/.hyperbox-cf}"
wr() { HOME="$CF_HOME" XDG_CONFIG_HOME="$CF_HOME/.config" wrangler "$@"; }

case "${1:-deploy}" in
  login) mkdir -p "$CF_HOME"; wr login ;;
  bucket) wr r2 bucket create hyperbox-images ;;
  deploy) node --test test/ && wr deploy ;;
  *) wr "$@" ;;
esac
