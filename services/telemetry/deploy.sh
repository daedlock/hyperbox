#!/usr/bin/env bash
# Deploy the analytics gate to the owner's Cloudflare account (`account_id` in wrangler.jsonc), with
# this computer's wrangler sign-in (../wrangler.sh).
#   ./deploy.sh            run the tests, then deploy
#   ./deploy.sh login      sign wrangler in (when it is not)
#   ./deploy.sh <args>     any other wrangler command
set -euo pipefail
cd "$(dirname "$0")"
. ../wrangler.sh

case "${1:-deploy}" in
  login) wr login ;;
  deploy) need_account; node --test 'test/*.test.ts' && wr deploy ;;
  *) wr "$@" ;;
esac
