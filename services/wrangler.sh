# Shared by the services' deploy.sh scripts: source it from a service folder (one with a
# wrangler.jsonc).
#
# wrangler uses the normal sign-in of this computer (`wrangler login`), and each wrangler.jsonc names
# the account with `account_id`, so a deploy reaches the right account whatever else the sign-in can
# see. To keep this sign-in apart from another one, set HYPERBOX_CF_HOME to a folder of its own:
# wrangler then keeps its sign-in there.

wr() {
  if [ -n "${HYPERBOX_CF_HOME:-}" ]; then
    mkdir -p "$HYPERBOX_CF_HOME"
    HOME="$HYPERBOX_CF_HOME" XDG_CONFIG_HOME="$HYPERBOX_CF_HOME/.config" wrangler "$@"
  else
    wrangler "$@"
  fi
}

# Stops with a clear message when the sign-in cannot reach the account in wrangler.jsonc.
need_account() {
  local account
  account=$(sed -n 's/^ *"account_id": *"\([0-9a-f]*\)".*/\1/p' wrangler.jsonc | head -n 1)
  if ! wr whoami 2>/dev/null | grep -q "$account"; then
    echo "wrangler is not signed in to the account $account. Run ./deploy.sh login, then try again." >&2
    exit 1
  fi
}
