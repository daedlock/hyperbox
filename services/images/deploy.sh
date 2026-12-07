#!/usr/bin/env bash
# Deploy the image host to the owner's Cloudflare account (`account_id` in wrangler.jsonc), with
# this computer's wrangler sign-in (../wrangler.sh).
#   ./deploy.sh            run the tests, then deploy
#   ./deploy.sh bucket     make the R2 bucket (once)
#   ./deploy.sh login      sign wrangler in (when it is not)
#   ./deploy.sh <args>     any other wrangler command
set -euo pipefail
cd "$(dirname "$0")"
. ../wrangler.sh

case "${1:-deploy}" in
  login) wr login ;;
  bucket) need_account; wr r2 bucket create hyperbox-images ;;
  deploy) need_account; node --test test/ && wr deploy ;;
  *) wr "$@" ;;
esac
