# Analytics gate

The Cloudflare Worker behind `t.hyperbox.email` (docs/adr/0026). The app sends its usage events here in batches; the Worker keeps only what `src/schema.json` allows and passes them to PostHog (EU cloud, project "Hyperbox"). The IP address goes nowhere: the Worker reads only the country that Cloudflare found for the request.

Zero dependencies, like the other services: TypeScript that `wrangler` bundles and that `node` (v23.6+) runs directly for the tests. No storage and no secrets: the PostHog project key in `wrangler.jsonc` is public (it can only send events).

## API

`POST /batch`: a JSON body, gzipped (`Content-Encoding: gzip`) or plain, at most 64 KB as sent and 512 KB unpacked:

```json
{ "id": "<install ID, UUID v4>",
  "common": { "version": "0.3.1", "os": "linux", "os_version": "6.18", "arch": "x86_64", "install": "appimage" },
  "events": [ { "event": "feature_used", "at": 1796700000000, "props": { "feature": "reply", "count": 3, "via": "key" } } ] }
```

- At most 100 events; `at` is milliseconds since 1970, at most 8 days old and 1 hour ahead.
- An event, a property or a value that `schema.json` does not allow is dropped without an error; the rest goes on.
- `204` when it is done (or nothing was left), `400` for a body that is not a batch, `413` too large, `429` more than 30 batches a minute from one address, `503` when PostHog did not take it (the app keeps the batch and tries later).

Each event reaches PostHog with the common properties, its own, `source: "app"` and the country (`$geoip_country_code`), with PostHog's own address lookup off and no person profile.

Once a day (03:17 UTC) the Worker reads the last 10 releases of `daedlock/hyperbox` on GitHub and sends one `release_downloads` event per file (`release`, `file`, `count`: the total so far, `source: "github"`).

## Change what the app may send

Change `src/schema.json`, the app's enum (`crates/analytics`) and docs/adr/0026 in one PR. The crate's tests read this file.

## Tests and deploy

```sh
node --test 'services/telemetry/test/*.test.ts'
services/telemetry/deploy.sh   # the tests, then wrangler deploy
```
