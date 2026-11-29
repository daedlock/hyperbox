# Google parity fixtures (HB-192, P-15)

The test `google_parity` (crates/conformance/tests/google_parity.rs) reads every `*.json` here.
For each file it serves `masters` as Google's answer to the series read
(`singleEvents=false&showDeleted=true`), syncs it through the real Google adapter and the store,
and compares the week rows with `instances`: Google's own expansion (`singleEvents=true`) of the
same window. Start and end must be equal to the minute. The test also prints how many
occurrences without an exception have an etag of their own instead of their master's: the
edit of an occurrence sends the master's etag, and the adapter takes the instance's own while
the series is unchanged, so both models work; the count says which one Google uses.

- `synthetic.json` (from `synthetic.py`): hard cases; its `instances` come from python-dateutil,
  not from Google.
- `owner.json`: the owner's real calendar, anonymized. P-15 does not merge until it passes.

## Make `owner.json` (the owner does this; no agent touches a real account)

1. Get an access token with the `https://www.googleapis.com/auth/calendar.readonly` scope (for
   example in the OAuth 2.0 Playground), and put it in `TOKEN`. Use the same window for both
   reads: the engine's window, from the start of the month one year back to the end of the month
   two years ahead.

   ```sh
   CAL=primary; MIN=2025-11-01T00:00:00Z; MAX=2028-12-01T00:00:00Z
   fetch() { # $1: file prefix, $2: singleEvents, $3: showDeleted
     page=""; n=0
     while :; do
       n=$((n+1))
       curl -sf -H "Authorization: Bearer $TOKEN" -G \
         "https://www.googleapis.com/calendar/v3/calendars/$CAL/events" \
         --data-urlencode "singleEvents=$2" --data-urlencode "showDeleted=$3" \
         --data-urlencode "timeMin=$MIN" --data-urlencode "timeMax=$MAX" \
         --data-urlencode "maxResults=250" ${page:+--data-urlencode "pageToken=$page"} \
         > "$1-$n.json" || return 1
       page=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("nextPageToken",""))' "$1-$n.json")
       [ -z "$page" ] && break
     done
   }
   fetch masters false true && fetch instances true false
   ```

2. Anonymize (titles, people, links and texts go; times, rules and etags stay), with the
   calendar's own time zone (Settings, or `timeZone` in the calendar list):

   ```sh
   python3 anonymize.py --zone Europe/Berlin --time-min $MIN --time-max $MAX \
     masters-*.json --instances instances-*.json --out owner.json
   rm masters-*.json instances-*.json
   ```

3. Look at `owner.json` before you commit it, then run
   `cargo test -p hyperbox-conformance --test google_parity`.
