// The shapes stored in D1 (JSON columns) and sent to the desktop app. Validation lives in
// validate.ts; everything here is plain data.

export type Range = [number, number]; // minutes from midnight, end exclusive

export interface Schedule {
  id: string;
  name: string;
  timezone: string;
  /** Index 0 = Sunday. */
  weekly: Range[][];
  /** Date ("YYYY-MM-DD") → its hours; an empty list is a day off. */
  overrides: Record<string, Range[]>;
}

export type LocationKind = "meet" | "jitsi" | "phone_host" | "phone_invitee" | "address" | "link" | "text" | "ask";

export interface Location {
  kind: LocationKind;
  /** The address, link, text or the host's phone number. */
  value?: string;
}

export type QuestionKind = "line" | "text" | "choice" | "choices" | "select" | "phone";

export interface Question {
  id: string;
  label: string;
  kind: QuestionKind;
  required: boolean;
  options?: string[];
}

export type Horizon =
  | { kind: "rolling"; days: number }
  | { kind: "range"; start: string; end: string }
  | { kind: "none" };

export interface Reminder {
  /** Minutes before the start. */
  before: number;
  to: "invitee" | "host";
}

export interface EmailTexts {
  confirmation?: string;
  reminder?: string;
  cancel?: string;
  followup?: string;
}

export interface EventTypeConfig {
  durations: number[];
  defaultDuration: number;
  locations: Location[];
  scheduleId: string;
  bufferBefore: number;
  bufferAfter: number;
  minNotice: number; // minutes
  horizon: Horizon;
  maxPerDay: number | null;
  maxPerWeek: number | null;
  increment: number;
  questions: Question[];
  allowGuests: boolean;
  maxGuests: number;
  /** Seats per time; 1 is one-on-one, more is a group event type. */
  seats: number;
  showSeatsLeft: boolean;
  requiresApproval: boolean;
  /** Invitees cannot cancel or reschedule within this many minutes of the start; 0 = always. */
  changeNotice: number;
  allowInviteeCancel: boolean;
  allowInviteeReschedule: boolean;
  redirectUrl: string | null;
  passDetailsToRedirect: boolean;
  confirmationNote: string;
  reminders: Reminder[];
  followup: { after: number; text: string } | null;
  emails: EmailTexts;
  notifyHost: boolean;
  color: number; // 1..4: the calendar colors of the design system
  /** One-off meetings: the only times offered (UTC ms). Null for normal event types. */
  fixedSlots: number[] | null;
}

export interface EventType {
  id: string;
  slug: string;
  title: string;
  description: string;
  secret: boolean;
  active: boolean;
  kind: "standard" | "one_off";
  config: EventTypeConfig;
  position: number;
}

export type BookingStatus = "confirmed" | "pending" | "canceled" | "declined";

export interface Booking {
  id: string;
  eventTypeId: string;
  start: number;
  end: number;
  status: BookingStatus;
  name: string;
  email: string;
  guests: string[];
  answers: Record<string, string | string[]>;
  timezone: string;
  location: Location | null;
  /** The resolved place: the Meet link, the address, the phone number. */
  place: string;
  noShow: boolean;
  hostNote: string;
  cancelReason: string;
  canceledBy: "host" | "invitee" | null;
  rescheduledFrom: string | null;
  createdAt: number;
}

export const DEFAULT_CONFIG: Omit<EventTypeConfig, "scheduleId"> = {
  durations: [30],
  defaultDuration: 30,
  locations: [{ kind: "meet" }],
  bufferBefore: 0,
  bufferAfter: 0,
  minNotice: 240,
  horizon: { kind: "rolling", days: 60 },
  maxPerDay: null,
  maxPerWeek: null,
  increment: 30,
  questions: [],
  allowGuests: true,
  maxGuests: 10,
  seats: 1,
  showSeatsLeft: true,
  requiresApproval: false,
  changeNotice: 0,
  allowInviteeCancel: true,
  allowInviteeReschedule: true,
  redirectUrl: null,
  passDetailsToRedirect: false,
  confirmationNote: "",
  reminders: [
    { before: 24 * 60, to: "invitee" },
    { before: 60, to: "invitee" },
  ],
  followup: null,
  emails: {},
  notifyHost: true,
  color: 1,
  fixedSlots: null,
};

export const WORKING_HOURS: Range[][] = [
  [],
  [[540, 1020]],
  [[540, 1020]],
  [[540, 1020]],
  [[540, 1020]],
  [[540, 1020]],
  [],
];
