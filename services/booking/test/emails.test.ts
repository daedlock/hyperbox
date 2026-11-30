import { test } from "node:test";
import assert from "node:assert/strict";
import type { HostRow, StoredBooking, StoredEventType } from "../src/db.ts";
import { fromName, render, renderHostNotice } from "../src/email/templates.ts";
import type { Env } from "../src/env.ts";
import { DEFAULT_CONFIG } from "../src/model.ts";
import { plain } from "../src/email/plain.ts";
import { bookingView, canCancel, noticeText, policyText } from "../src/views.ts";

const env = { PUBLIC_URL: "https://book.example.com" } as Env;
const host: HostRow = {
  id: "h1", slug: "hossam", name: "Hossam <Admin>", email: "host@example.com", timezone: "Europe/Berlin", welcome: "", avatar_url: null,
  brand_color: null, notify_email: 1, locale: "en", api_key_hash: "", created_at: 0,
};
const et: StoredEventType = {
  id: "et1", slug: "intro", title: "Intro call", description: "", secret: false, active: true, kind: "standard", position: 0, deleted: false,
  config: {
    ...structuredClone(DEFAULT_CONFIG), scheduleId: "s1", changeNotice: 1440,
    emails: { confirmation: "Hi {invitee_name}, see you {event_time} at {location}. Change: {manage_link}" },
    questions: [{ id: "q1", label: "Topic", kind: "line", required: true }],
  },
};
const start = Date.parse("2026-11-25T14:00:00Z");
const booking: StoredBooking = {
  id: "b1", token: "tok_123456789", hostId: "h1", eventTypeId: "et1", start, end: start + 1800_000, status: "confirmed", name: "Lina <b>",
  email: "lina@example.com", guests: [], answers: { q1: "Plans" }, timezone: "America/New_York", location: { kind: "meet" },
  place: "https://meet.google.com/abc", noShow: false, hostNote: "", cancelReason: "", canceledBy: null, rescheduledFrom: null, createdAt: 0, eventRef: null, icsUid: "b1@hyperbox-booking",
};

test("confirmation: the host's text with its variables, both zones, escaped HTML, the .ics", () => {
  const m = render("confirmation", "invitee", { env, host, et, booking, extra: {} });
  assert.equal(m.to, "lina@example.com");
  assert.equal(m.replyTo, "host@example.com");
  assert.equal(m.fromName, "Hossam Admin via Hyperbox");
  assert.match(m.subject, /^Confirmed: Intro call with Hossam <Admin>, Wed, Nov 25, 09:00$/);
  assert.match(m.text, /Hi Lina <b>, see you Wednesday, November 25, 2026, 09:00–09:30 \(America\/New_York\) at https:\/\/meet\.google\.com\/abc\./);
  assert.match(m.text, /15:00–15:30 \(Europe\/Berlin\)/);
  assert.match(m.text, /Change: https:\/\/book\.example\.com\/booking\/tok_123456789/);
  assert.ok(m.html.includes("Lina &lt;b&gt;") && !m.html.includes("Lina <b>"));
  assert.equal(m.attachments[0].filename, "invite.ics");
  assert.match(m.attachments[0].content, /SUMMARY:Intro call with Hossam <Admin>/);
  assert.match(m.attachments[0].content, /^UID:b1@hyperbox-booking$/m);
});

test("host emails carry the answers and reply to the invitee", () => {
  const m = render("new_booking", "host", { env, host, et, booking, extra: {} });
  assert.equal(m.to, "host@example.com");
  assert.equal(m.replyTo, "lina@example.com");
  assert.match(m.text, /Topic: Plans/);
  assert.match(m.text, /^When: Wednesday, November 25, 2026, 15:00–15:30 \(Europe\/Berlin\)$/m);
});

test("rescheduled shows the old time struck; reminders say how soon", () => {
  const moved = render("rescheduled", "invitee", { env, host, et, booking, extra: { oldStart: start - 86_400_000 } });
  assert.match(moved.text, /Was: Tuesday, November 24/);
  assert.match(moved.html, /line-through/);
  assert.match(render("reminder", "invitee", { env, host, et, booking, extra: { before: 60 } }).subject, /in 1 hour$/);
  assert.match(renderHostNotice("recovery", host, { code: "123456" }).text, /123456/);
});

test("plain() breaks every link a mail client could make, and keeps times and words", () => {
  const cases: [string, string][] = [
    ["Pay at https://evil.example/login now", "Pay at evil[.]example/login now"],
    ["HTTP://Evil.Example", "Evil[.]Example"],
    ["see www.evil.example", "see www[.]evil[.]example"],
    ["evil.example", "evil[.]example"],
    ["write to boss@evil.example", "write to boss@evil[.]example"],
    ["paypal\u200B.com", "paypal[.]com"],
    ["xn--pypal-4ve.com", "xn--pypal-4ve[.]com"],
    ["пример.рф", "пример[.]рф"],
    ["evil\uFF0Eexample", "evil[.]example"],
    ["evil\u3002example", "evil[.]example"],
    ["javascript:alert(1)", "alert(1)"],
    ["mailto:boss@evil.example", "boss@evil[.]example"],
    ["See you at 10.30, room 4.2. Thanks.", "See you at 10.30, room 4.2. Thanks."],
  ];
  for (const [input, want] of cases) assert.equal(plain(JSON.parse(`"${input}"`)), want, input);
});

test("host text in invitee mail has no link; the service's own links and the abuse line stay", () => {
  const phish = "Your account is locked. Verify at https://evil.example/verify or www.evil.example";
  const bad: StoredEventType = {
    ...et,
    title: "Refund from evil.example",
    config: { ...et.config, emails: { confirmation: `${phish}. Manage: {manage_link}` }, confirmationNote: "Call evil.example", allowInviteeCancel: true },
  };
  const badHost = { ...host, name: "Support evil.example" };
  for (const template of ["confirmation", "canceled", "declined", "ask_reschedule", "reminder"] as const) {
    const m = render(template, "invitee", { env, host: badHost, et: bad, booking: { ...booking, name: "Lina https://evil.example" }, extra: { message: phish, before: 60 } });
    for (const part of [m.subject, m.fromName, m.text, m.html, ...m.attachments.map((a) => a.content)]) {
      assert.ok(!/evil\.example|https:\/\/evil/.test(part), `${template}: ${part.slice(0, 200)}`);
    }
    assert.match(m.text, /report it to abuse@hyperbox\.email/);
  }
  const m = render("confirmation", "invitee", { env, host: badHost, et: bad, booking, extra: {} });
  assert.match(m.text, /Manage: https:\/\/book\.example\.com\/booking\/tok_123456789/);
  assert.match(m.html, /href="https:\/\/book\.example\.com\/booking\/tok_123456789\?action=cancel"/);
  assert.match(m.text, /evil\[\.\]example\/verify/);
});

test("invitee answers in host mail have no link", () => {
  const m = render("new_booking", "host", { env, host, et, booking: { ...booking, answers: { q1: "Click https://evil.example" } }, extra: {} });
  assert.match(m.text, /Topic: Click evil\[\.\]example/);
});

test("header-breaking characters never reach the sender name", () => {
  assert.equal(fromName('Ev"il\r\nBcc: x'), "EvilBcc: x via Hyperbox");
});

test("views: notice policy, cancel window, place hidden while pending", () => {
  assert.equal(noticeText(1440), "1 day");
  assert.equal(noticeText(120), "2 hours");
  assert.equal(noticeText(90), "90 minutes");
  assert.equal(policyText(et), "Changes need 1 day's notice.");
  assert.equal(canCancel(booking, et, start - 2 * 86_400_000), true);
  assert.equal(canCancel(booking, et, start - 3600_000), false);
  const pending = bookingView(env, host, et, { ...booking, status: "pending" }, 0);
  assert.equal(pending.place, "");
  assert.equal(pending.location?.label, "Google Meet");
  assert.match(pending.calendarLinks.google, /^https:\/\/calendar\.google\.com\/calendar\/render\?action=TEMPLATE/);
});
