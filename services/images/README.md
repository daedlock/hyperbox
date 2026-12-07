# Image host

The Cloudflare Worker behind `r2.hyperbox.email` (owner, 2026-12-07). Hyperbox uploads the images of a signature here (the logo and the link icons), so every mail program can show them: an image inside the mail shows as an attachment in some programs, and a `data:` image shows in almost none. The images are public and never change: each one's name is the SHA-256 of its bytes. The bucket is R2 `hyperbox-images`.

Zero dependencies, like the booking service: TypeScript that `wrangler` bundles and that `node` (v23.6+) runs directly for the tests. No D1 and no secrets: it shares nothing with the booking service.

## API

`POST /i`: the image's bytes as the body, with `Authorization: Bearer <install key>`.
- The install key is made by the app on first use and kept in the keyring: `hbi_` and 32 random bytes, base64url (43 characters). It is not a secret from the person; it limits uploads and finds one install in a report of abuse (the host keeps a hash of it with each image, never the key).
- The format comes from the bytes, never from the name or the `Content-Type`: PNG, JPEG or GIF only (the formats every mail program shows), at most 1 MiB and 2048 px on each side. An SVG, HTML or any other file is refused.
- `201 {"url":"https://r2.hyperbox.email/i/<sha256>.png","width":256,"height":256,"bytes":5120}`. The same bytes give the same URL, and a second upload writes nothing.
- Errors: `{"error": …}` with `401 bad_key`, `413 too_large`, `400 empty`, `415 bad_image`, `429 rate_limited` (20 uploads a minute for each key, 40 for each client address).

`GET /i/<sha256>.<png|jpg|gif>` (and `HEAD`): the image, `Cache-Control: public, max-age=31536000, immutable`, its SHA-256 as the `ETag` (`304` for `If-None-Match`), `X-Content-Type-Options: nosniff`, and `Content-Security-Policy: default-src 'none'; sandbox`, so an image opened on its own runs and loads nothing. Every other path is `404`.

## Tests

```sh
node --test services/images/test/
```

Type check (TypeScript is not a dependency; use any `tsc` 5.8 or later): `cd services/images && wrangler types --include-env=false && tsc -p .`

## Deploy (owner)

`deploy.sh` runs wrangler with this computer's sign-in, as the booking service does (`../wrangler.sh`): it first checks that the sign-in reaches the account in `wrangler.jsonc`.

```sh
services/images/deploy.sh login    # only when wrangler is not signed in to the account
services/images/deploy.sh bucket   # once: makes the R2 bucket hyperbox-images
services/images/deploy.sh          # runs the tests, then deploys; the custom domain r2.hyperbox.email comes with it
```
