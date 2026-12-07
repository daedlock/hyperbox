# The domain: hyperbox.email

The owner bought `hyperbox.email` at Namecheap on 2026-11-29 (WHOIS privacy on, auto-renew on). Namecheap is the registrar only: its nameservers are `arya.ns.cloudflare.com` and `pete.ns.cloudflare.com`. Make all DNS changes in Cloudflare (the owner's personal account, Free plan, zone id `9a4eba05ee354ee8e2e9d3a1b17f72e4`), never in Namecheap. The old "Redirect Domain" entry at Namecheap has no effect.

## Names

| Name | What | How |
| --- | --- | --- |
| `hyperbox.email` | The landing page (repo `daedlock/hushbox-site`) | Custom domain of the Pages project `hushbox` |
| `www.hyperbox.email` | 301 to `https://hyperbox.email/<path>` (the query stays) | Redirect rule "www to apex (301)" |
| `book.hyperbox.email` | The booking service | Custom domain of the Worker `hyperbox-booking` (`routes` in `services/booking/wrangler.jsonc`) |
| `r2.hyperbox.email` | The image host: logos and link icons of signatures | Custom domain of the Worker `hyperbox-images` (`routes` in `services/images/wrangler.jsonc`), R2 bucket `hyperbox-images` |
| `hyperbox-booking.hossam-saraya.workers.dev` | The same Worker | Stays on: app builds from before the domain call it |

The old Worker `hushbox-booking` and the D1 database `hushbox-booking` are not used by the domain. Do not remove them without the owner.

## DNS records

| Type | Name | Content | Proxy | Made by | Why |
| --- | --- | --- | --- | --- | --- |
| CNAME | `hyperbox.email` | `hushbox-9rr.pages.dev` | on | Pages custom domain | The landing page (Cloudflare flattens the CNAME at the apex) |
| AAAA | `www` | `100::` | on | by hand | A name for the redirect rule only; no request reaches an origin |
| (Worker) | `book` | Worker `hyperbox-booking` | on | Worker custom domain | The booking service. Do not edit it by hand |
| MX | `hyperbox.email` | `route1.mx.cloudflare.net` (94), `route2` (26), `route3` (32) | – | Email Routing | Receives mail for the aliases (see Mail) |
| TXT | `hyperbox.email` | `v=spf1 include:_spf.mx.cloudflare.net ~all` | – | Email Routing | SPF. The only SPF record of the apex. It covers forwarded mail and Email Sending, which uses the same Cloudflare senders |
| TXT | `cf2024-1._domainkey` | `v=DKIM1; h=sha256; k=rsa; p=…` | – | Email Routing | DKIM for forwarded mail |
| MX | `cf-bounce` | `route1/2/3.mx.cloudflare.net` (94, 26, 32) | – | Email Sending | The return path (envelope sender) of sent mail; bounces come back here |
| TXT | `cf-bounce` | `v=spf1 include:_spf.mx.cloudflare.net ~all` | – | Email Sending | SPF of the return path. It is on a subdomain, so the apex keeps one SPF record |
| TXT | `cf-bounce._domainkey` | `v=DKIM1; h=sha256; k=rsa; p=…` | – | Email Sending | DKIM of mail from the apex (selector `cf-bounce`, `d=hyperbox.email`), so DMARC aligns |
| MX | `cf-bounce.notify` | `route1/2/3.mx.cloudflare.net` (94, 26, 32) | – | Email Sending | The return path of booking mail (`book@notify.hyperbox.email`) |
| TXT | `cf-bounce.notify` | `v=spf1 include:_spf.mx.cloudflare.net ~all` | – | Email Sending | SPF of that return path |
| TXT | `cf-bounce._domainkey.notify` | `v=DKIM1; h=sha256; k=rsa; p=…` | – | Email Sending | DKIM of booking mail (`d=notify.hyperbox.email`), so DMARC aligns |
| TXT | `_dmarc.notify` | `v=DMARC1; p=reject;` | – | Email Sending | DMARC of the booking subdomain. It replaces the apex record for `notify`: stricter, and it asks for no reports |
| TXT | `_dmarc` | `v=DMARC1; p=quarantine; rua=mailto:dmarc@hyperbox.email` | – | by hand | DMARC; reports come to the `dmarc@` alias. Email Sending suggests `v=DMARC1; p=reject;`: we keep ours, because it also asks for reports |
| TXT | `hyperbox.email` | `google-site-verification=…` | – | Google verification session | Google Search Console owns the domain with it. Never change or delete it |

Email Routing and Email Sending make and keep their own records. To see them: `./deploy.sh email routing dns get hyperbox.email` and `./deploy.sh email sending dns get hyperbox.email` (in `services/booking`).

## Mail

**Email Routing** (on since 2026-11-29). Each alias forwards to the owner's address `the owner’s personal address`, a destination address that was verified on 2026-02-20. The catch-all is off (it drops). There is no `noreply@`.

| Alias | Rule name |
| --- | --- |
| `support@hyperbox.email` | `support@ to owner` |
| `security@hyperbox.email` | `security@ to owner` (the contact in `/.well-known/security.txt`) |
| `hello@hyperbox.email` | `hello@ to owner` |
| `privacy@hyperbox.email` | `privacy@ to owner` |
| `legal@hyperbox.email` | `legal@ to owner` |
| `abuse@hyperbox.email` | `abuse@ to owner` |
| `postmaster@hyperbox.email` | `postmaster@ to owner` |
| `dmarc@hyperbox.email` | `dmarc@ to owner` (DMARC reports) |

To add an alias: `./deploy.sh email routing rules create hyperbox.email --match-type literal --match-field to --match-value <alias>@hyperbox.email --action-type forward --action-value the owner’s personal address --name "<alias>@ to owner"`.

**Email Sending** (on since 2026-11-29 for the apex, since 2026-11-30 for `notify.hyperbox.email`). The booking Worker sends from `book@notify.hyperbox.email` through its `EMAIL` binding (`send_email` and `MAIL_FROM` in `services/booking/wrangler.jsonc`). It is transactional mail only. Booking mail has its own subdomain, so a host who abuses it hurts the reputation of `notify` only, never the mail of the apex aliases. On the Workers Free plan, Email Sending delivers only to verified destination addresses of the account; mail to any other person needs the Workers Paid plan (3,000 mails a month included, then $0.35 per 1,000). A refused mail is a failed job that `cron.ts` retries a few times and then stops.

## HTTPS

SSL/TLS mode Full (strict), Always Use HTTPS on, minimum TLS 1.2, TLS 1.3 on. HSTS is off: turn it on only when every name above answers over HTTPS.

## Check

```sh
doh() { curl -s -H 'accept: application/dns-json' "https://cloudflare-dns.com/dns-query?name=$1&type=$2"; }
doh hyperbox.email NS; doh hyperbox.email MX; doh hyperbox.email TXT; doh _dmarc.hyperbox.email TXT
doh cf-bounce.hyperbox.email MX; doh cf-bounce.hyperbox.email TXT; doh cf-bounce._domainkey.hyperbox.email TXT
doh cf-bounce.notify.hyperbox.email MX; doh cf-bounce._domainkey.notify.hyperbox.email TXT; doh _dmarc.notify.hyperbox.email TXT
curl -sI https://hyperbox.email/ | head -1
curl -sI https://www.hyperbox.email/x?y=1 | grep -i -e '^HTTP' -e '^location'
curl -s https://hyperbox.email/.well-known/security.txt
curl -sI https://book.hyperbox.email/ | grep -i -e '^HTTP' -e '^location'   # 302 to https://hyperbox.email
curl -sI https://hyperbox-booking.hossam-saraya.workers.dev/ | head -1
```
