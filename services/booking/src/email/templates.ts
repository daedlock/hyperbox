// Every email the service sends, as a plain-text part and a simple light HTML part.

import type { HostRow, StoredBooking, StoredEventType } from "../db.ts";
import type { Env } from "../env.ts";
import type { Extra, Template } from "../jobs.ts";
import { bookingIcs, eventUrl, locationLabel, manageUrl, noticeText } from "../views.ts";
import { escapeHtml } from "../html.ts";
import { short, when } from "./format.ts";
import { plain } from "./plain.ts";

export interface Attachment {
  filename: string;
  type: string;
  content: string;
}

export interface Mail {
  to: string;
  fromName: string;
  replyTo: string | null;
  subject: string;
  text: string;
  html: string;
  attachments: Attachment[];
}

interface Letter {
  subject: string;
  heading: string;
  paragraphs: string[];
  details: [string, string][];
  /** Shown struck through: the old time of a rescheduled booking. */
  was?: string;
  buttons: [string, string][];
  footer: string;
}

const ACCENT = "#4646c0";
const TEXT = "#1a1a1f";
const MUTED = "#55555f";
const FONT = "-apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, Helvetica, Arial, sans-serif";

function toHtml(l: Letter): string {
  const p = (s: string) => `<p style="margin:0 0 16px;">${escapeHtml(s).replace(/\n/g, "<br>")}</p>`;
  const rows = l.details
    .map(([k, v]) => `<tr><td style="padding:6px 16px 6px 0;color:${MUTED};vertical-align:top;white-space:nowrap;">${escapeHtml(k)}</td><td style="padding:6px 0;vertical-align:top;">${escapeHtml(v).replace(/\n/g, "<br>")}</td></tr>`)
    .join("");
  const was = l.was ? `<tr><td style="padding:6px 16px 6px 0;color:${MUTED};vertical-align:top;">Was</td><td style="padding:6px 0;color:${MUTED};text-decoration:line-through;">${escapeHtml(l.was)}</td></tr>` : "";
  const buttons = l.buttons
    .map(([label, href]) => `<a href="${escapeHtml(href)}" style="display:inline-block;margin:0 8px 8px 0;padding:10px 16px;border-radius:8px;background:${ACCENT};color:#ffffff;text-decoration:none;font-weight:600;">${escapeHtml(label)}</a>`)
    .join("");
  return `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>${escapeHtml(l.subject)}</title></head>
<body style="margin:0;padding:0;background:#f5f5f7;">
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="background:#f5f5f7;padding:24px 12px;"><tr><td align="center">
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="max-width:560px;background:#ffffff;border:1px solid #e4e4ea;border-radius:12px;">
<tr><td style="padding:32px;font-family:${FONT};font-size:15px;line-height:1.55;color:${TEXT};">
<h1 style="margin:0 0 16px;font-size:20px;line-height:1.3;font-weight:600;">${escapeHtml(l.heading)}</h1>
${l.paragraphs.map(p).join("")}
${rows || was ? `<table role="presentation" cellpadding="0" cellspacing="0" style="margin:0 0 16px;font-size:15px;color:${TEXT};">${was}${rows}</table>` : ""}
${buttons ? `<div style="margin:8px 0 0;">${buttons}</div>` : ""}
</td></tr></table>
<p style="max-width:560px;margin:16px auto 0;font-family:${FONT};font-size:12px;line-height:1.5;color:${MUTED};">${escapeHtml(l.footer)}</p>
</td></tr></table></body></html>`;
}

function toText(l: Letter): string {
  const parts = [l.heading, "", ...l.paragraphs.flatMap((p) => [p, ""])];
  if (l.was) parts.push(`Was: ${l.was}`);
  for (const [k, v] of l.details) parts.push(`${k}: ${v}`);
  if (l.was || l.details.length) parts.push("");
  for (const [label, href] of l.buttons) parts.push(`${label}: ${href}`);
  if (l.buttons.length) parts.push("");
  parts.push("--", l.footer);
  return parts.join("\n");
}

/** The sender name: "<Host> via Hyperbox", without characters that would break the header. */
export function fromName(host: string): string {
  return `${host.replace(/["<>\\\r\n\u0000-\u001F]/g, "").slice(0, 60)} via Hyperbox`;
}

export interface Context {
  env: Env;
  host: HostRow;
  et: StoredEventType;
  booking: StoredBooking;
  extra: Extra;
}

function fill(text: string, vars: Record<string, string>): string {
  return text.replace(/\{(invitee_name|host_name|event_name|event_time|location|manage_link)\}/g, (_, k: string) => vars[k] ?? "");
}

/** The place as each side reads it: a phone call names who calls from the reader's side. */
function placeOf(b: StoredBooking, to: "invitee" | "host", hostName: string): string {
  const l = b.location;
  if (to === "host" && l && (l.kind === "phone_invitee" || l.kind === "phone_host")) {
    const who = b.name.trim().split(/\s+/)[0] || "The invitee";
    const number = l.kind === "phone_invitee" && l.value ? ` (${l.value})` : "";
    return l.kind === "phone_invitee" ? `Phone call · you call ${who}${number}` : `Phone call · ${who} calls you`;
  }
  if (b.status === "confirmed" && b.place) return b.place;
  return l ? locationLabel(l, hostName) : "";
}

/** The time in the reader's zone, then in the other side's zone when it differs. */
function times(start: number, end: number, primary: string, secondary: string): string {
  return primary === secondary ? when(start, end, primary) : `${when(start, end, primary)}\n${when(start, end, secondary)}`;
}

export function render(template: Exclude<Template, "calendar_error">, to: "invitee" | "host", ctx: Context): Mail {
  const { env, et: storedEt, booking: stored, extra } = ctx;
  // Every text that a person typed goes through plain(); the place and the service's links do not.
  const host = { ...ctx.host, name: plain(ctx.host.name) };
  const et = { ...storedEt, title: plain(storedEt.title) };
  const b = { ...stored, name: plain(stored.name), cancelReason: plain(stored.cancelReason) };
  const inviteeSide = to === "invitee";
  const zone = inviteeSide ? b.timezone : host.timezone;
  const otherZone = inviteeSide ? host.timezone : b.timezone;
  const manage = manageUrl(env, b.token);
  const vars = {
    invitee_name: b.name,
    host_name: host.name,
    event_name: et.title,
    event_time: when(b.start, b.end, zone),
    location: placeOf(b, to, host.name),
    manage_link: manage,
  };
  const custom = (key: "confirmation" | "reminder" | "cancel" | "followup") => (et.config.emails[key] ? fill(plain(et.config.emails[key] as string), vars) : null);
  const details: [string, string][] = [
    ["What", et.title],
    ["When", times(b.start, b.end, zone, otherZone)],
  ];
  const place = placeOf(b, to, host.name);
  if (place) details.push(["Where", place]);
  if (inviteeSide) details.push(["With", host.name]);
  else details.push(["Invitee", `${b.name} <${b.email}>`]);
  if (b.guests.length) details.push(["Guests", b.guests.join(", ")]);
  const answers: [string, string][] = et.config.questions
    .filter((q) => b.answers[q.id] !== undefined)
    .map((q) => {
      const a = b.answers[q.id];
      return [plain(q.label), plain(Array.isArray(a) ? a.join(", ") : a)];
    });
  const changeButtons: [string, string][] = [];
  if (et.config.allowInviteeReschedule && et.kind === "standard") changeButtons.push(["Reschedule", `${manage}?action=reschedule`]);
  if (et.config.allowInviteeCancel) changeButtons.push(["Cancel", `${manage}?action=cancel`]);
  const rebook: [string, string][] = et.active && !et.deleted && et.kind === "standard" ? [["Book another time", eventUrl(env, host.slug, et.slug)]] : [];
  const invite = () => `${et.title} with ${host.name}, ${short(b.start, zone)}`;
  const footerInvitee = `Sent by Hyperbox for ${host.name}. Reply to this email to reach ${host.name}. If you did not expect this email, report it to abuse@hyperbox.email.`;
  const footerHost = "Sent by Hyperbox Booking. Manage your bookings in Hyperbox.";
  const message = extra.message ? [plain(extra.message)] : [];

  let l: Letter;
  switch (template) {
    case "confirmation":
      l = {
        subject: `Confirmed: ${invite()}`,
        heading: "You are booked",
        paragraphs: [custom("confirmation") ?? `Your ${et.title} with ${host.name} is booked. ${host.name}'s calendar sends the invitation.`, ...(et.config.confirmationNote ? [plain(et.config.confirmationNote)] : [])],
        details,
        buttons: changeButtons,
        footer: footerInvitee,
      };
      break;
    case "new_booking":
      l = { subject: `New booking: ${b.name}, ${et.title}, ${short(b.start, zone)}`, heading: `${b.name} booked ${et.title}`, paragraphs: [], details: [...details, ...answers], buttons: [], footer: footerHost };
      break;
    case "requested":
      l = {
        subject: `Requested: ${invite()}`,
        heading: "Your request is sent",
        paragraphs: [`${host.name} will confirm this time by email.`],
        details,
        buttons: et.config.allowInviteeCancel ? [["Cancel the request", `${manage}?action=cancel`]] : [],
        footer: footerInvitee,
      };
      break;
    case "approval_request":
      l = {
        subject: `Booking request: ${b.name}, ${et.title}, ${short(b.start, zone)}`,
        heading: `${b.name} asks to book ${et.title}`,
        paragraphs: ["Approve or decline the request in Hyperbox. The time is held until you do."],
        details: [...details, ...answers],
        buttons: [],
        footer: footerHost,
      };
      break;
    case "held":
      l = {
        subject: `Confirm a booking: ${b.name}, ${et.title}, ${short(b.start, zone)}`,
        heading: `${b.name} booked ${et.title}`,
        paragraphs: ["Booking could not reach your calendar, so this time is held. Sign in to your calendar again in Hyperbox, then approve the booking."],
        details: [...details, ...answers],
        buttons: [],
        footer: footerHost,
      };
      break;
    case "declined":
      l = {
        subject: `Not confirmed: ${invite()}`,
        heading: `${host.name} could not confirm this time`,
        paragraphs: message,
        details,
        buttons: rebook,
        footer: footerInvitee,
      };
      break;
    case "reminder": {
      const soon = `in ${noticeText(extra.before ?? 60)}`;
      l = inviteeSide
        ? { subject: `Reminder: ${et.title} with ${host.name} ${soon}`, heading: `${et.title} starts ${soon}`, paragraphs: [custom("reminder") ?? `Your ${et.title} with ${host.name} starts ${soon}.`], details, buttons: changeButtons, footer: footerInvitee }
        : { subject: `Reminder: ${et.title} with ${b.name} ${soon}`, heading: `${et.title} starts ${soon}`, paragraphs: [], details, buttons: [], footer: footerHost };
      break;
    }
    case "canceled":
      l = inviteeSide
        ? {
            subject: `Canceled: ${invite()}`,
            heading: `${et.title} is canceled`,
            paragraphs: [custom("cancel") ?? (extra.by === "invitee" ? "Your booking is canceled." : `${host.name} canceled ${et.title}.`), ...message],
            details,
            buttons: rebook,
            footer: footerInvitee,
          }
        : {
            subject: `Canceled: ${b.name}, ${et.title}, ${short(b.start, zone)}`,
            heading: `${b.name} canceled ${et.title}`,
            paragraphs: b.cancelReason ? [`Reason: ${b.cancelReason}`] : [],
            details,
            buttons: [],
            footer: footerHost,
          };
      break;
    case "rescheduled":
      l = {
        subject: `Rescheduled: ${inviteeSide ? invite() : `${b.name}, ${et.title}, ${short(b.start, zone)}`}`,
        heading: `${et.title} has a new time`,
        paragraphs: message,
        was: extra.oldStart !== undefined ? when(extra.oldStart, extra.oldStart + (b.end - b.start), zone) : undefined,
        details: details.map(([k, v]) => [k === "When" ? "Now" : k, v] as [string, string]),
        buttons: inviteeSide ? changeButtons : [],
        footer: inviteeSide ? footerInvitee : footerHost,
      };
      break;
    case "ask_reschedule":
      l = {
        subject: `${host.name} asks to find a new time`,
        heading: "Please pick a new time",
        paragraphs: [`${host.name} asks you to move ${et.title}.`, ...message],
        details,
        buttons: [["Pick a new time", `${manage}?action=reschedule`]],
        footer: footerInvitee,
      };
      break;
    case "followup":
      l = {
        subject: `${et.title} with ${host.name}`,
        heading: `Thank you for meeting ${host.name}`,
        paragraphs: [et.config.followup ? fill(plain(et.config.followup.text), vars) : (custom("followup") ?? "")].filter(Boolean),
        details: [],
        buttons: [],
        footer: footerInvitee,
      };
      break;
  }
  const m = mail(l, inviteeSide ? b.email : host.email, host.name, inviteeSide ? host.email : b.email);
  if (template === "confirmation") m.attachments.push({ filename: "invite.ics", type: "text/calendar; method=PUBLISH", content: bookingIcs(env, host, et, b, Date.now()) });
  return m;
}

/** To the owner's abuse alias: a host whose mail the service stopped, and how to lift the stop. */
export function renderAbuseReport(to: string, host: HostRow, why: string): Mail {
  const l: Letter = {
    subject: `Booking mail stopped: ${host.slug}`,
    heading: "Hyperbox stopped a host's booking emails",
    paragraphs: [why, "To lift the stop, see \"Mail abuse\" in services/booking/README.md."],
    details: [
      ["Host id", host.id],
      ["Link", host.slug],
      ["Name", plain(host.name)],
      ["Signed up", new Date(host.created_at).toISOString()],
    ],
    buttons: [],
    footer: "Sent by Hyperbox Booking.",
  };
  return { ...mail(l, to, "Hyperbox", null), fromName: "Hyperbox" };
}

function mail(l: Letter, to: string, hostName: string, replyTo: string | null): Mail {
  return { to, fromName: fromName(hostName), replyTo, subject: l.subject, text: toText(l), html: toHtml(l), attachments: [] };
}

/** Emails to the host that belong to no booking. */
export function renderHostNotice(kind: "calendar_error" | "recovery" | "mail_limit" | "mail_suspended", host: { name: string; email: string }, extra: { account?: string; code?: string; cap?: number }): Mail {
  const l: Letter =
    kind === "mail_suspended"
      ? {
          subject: "Hyperbox stopped your booking emails",
          heading: "Your booking emails are stopped",
          paragraphs: [
            "A recipient reported a booking email as spam, or too many booking emails bounced. Hyperbox stopped all emails from your booking link to protect the people who get them.",
            "Bookings still work, but invitees get no confirmations or reminders. To start the emails again, write to support@hyperbox.email.",
          ],
          details: [],
          buttons: [],
          footer: "Sent by Hyperbox Booking.",
        }
      : kind === "mail_limit"
      ? {
          subject: "Booking emails wait until tomorrow",
          heading: "Your booking link reached its daily email limit",
          paragraphs: [
            `Hyperbox sends at most ${extra.cap} emails to invitees each day (UTC) for one booking link. The other emails go out tomorrow.`,
            "Bookings still work. For a higher limit, write to support@hyperbox.email.",
          ],
          details: [],
          buttons: [],
          footer: "Sent by Hyperbox Booking.",
        }
      : kind === "calendar_error"
      ? {
          subject: "Booking cannot reach your calendar",
          heading: "Sign in to your calendar again",
          paragraphs: [
            `Booking cannot reach your ${extra.account ?? ""} calendar. Sign in again in Hyperbox.`,
            "Until then, your link still works: new bookings are held, and you confirm them in Hyperbox.",
          ],
          details: [],
          buttons: [],
          footer: "Sent by Hyperbox Booking.",
        }
      : {
          subject: `Your Hyperbox Booking code: ${extra.code}`,
          heading: "Your sign-in code",
          paragraphs: [`Enter this code in Hyperbox: ${extra.code}`, "It works for 15 minutes. If you did not ask for it, ignore this email."],
          details: [],
          buttons: [],
          footer: "Sent by Hyperbox Booking.",
        };
  return mail(l, host.email, "Hyperbox", null);
}
