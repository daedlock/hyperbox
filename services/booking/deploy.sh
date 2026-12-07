#!/usr/bin/env bash
# Deploy the booking service to the owner's Cloudflare account (`account_id` in wrangler.jsonc),
# with this computer's wrangler sign-in (../wrangler.sh). Not signed in: `./deploy.sh login`.
set -euo pipefail
cd "$(dirname "$0")"
. ../wrangler.sh

case "${1:-deploy}" in
  login)
    wr login
    ;;
  secrets)
    need_account
    # The Google client must be the desktop app's client: the refresh tokens the app uploads
    # belong to it. Values go from the file to wrangler's stdin, never to the terminal.
    env_file="${HYPERBOX_HOME:-$HOME/.hyperbox}/google.env"
    value() { sed -n "s/^HYPERBOX_$1=//p" "$env_file" | tr -d '\n'; }
    value GOOGLE_CLIENT_ID | wr secret put GOOGLE_CLIENT_ID
    value GOOGLE_CLIENT_SECRET | wr secret put GOOGLE_CLIENT_SECRET
    if ! wr secret list | grep -q '"MASTER_KEY"'; then
      # Made once. A new key makes every stored credential unreadable: a Worker without the
      # key while the database holds hosts (for example one deployed under another name) must
      # get the existing key, never a new one.
      hosts="$(wr d1 execute hyperbox-booking --remote --json --command "SELECT COUNT(*) AS n FROM hosts" \
        | sed -n 's/.*"n": *\([0-9]*\).*/\1/p' | head -n 1)"
      if [ "${hosts:-1}" != "0" ]; then
        echo "MASTER_KEY is missing, and the database has hosts: put the existing key (wr secret put MASTER_KEY)." >&2
        exit 1
      fi
      head -c 32 /dev/urandom | base64 | tr -d '\n' | wr secret put MASTER_KEY
    fi
    ;;
  deploy)
    # Extra arguments would be dropped, and a "--dry-run" would deploy for real.
    if [ "$#" -gt 1 ]; then
      echo "./deploy.sh deploy takes no arguments. For a dry run: ./deploy.sh deploy-dry-run" >&2
      exit 1
    fi
    need_account
    wr d1 migrations apply hyperbox-booking --remote
    wr deploy
    ;;
  deploy-dry-run)
    wr deploy --dry-run --outdir "$(mktemp -d)"
    ;;
  tail)
    wr tail
    ;;
  *)
    wr "$@"
    ;;
esac
