const EN = {
  poweredBy: "Powered by",
  poweredByHyperbox: "Powered by Hyperbox",
  min: "{n} min",
  selectDateTime: "Select a date and time",
  timeZone: "Time zone",
  searchTz: "Search time zones",
  noTz: "No matching time zones",
  prevMonth: "Previous month",
  nextMonth: "Next month",
  noTimesMonth: "No free times in {month}",
  viewNext: "View next free day",
  noFreeTitle: "No free times to book",
  noFreeDesc: "Send {name} an email to find a time.",
  emailHost: "Email {name}",
  pickDayHint: "Pick a day to see times",
  timesOn: "{n} times on {date}",
  oneTimeOn: "1 time on {date}",
  timeFormat: "Time format",
  hour12: "12h",
  hour24: "24h",
  hour12Name: "",
  hour24Name: "",
  next: "Next",
  nextFor: "Next: {time}",
  back: "Back",
  spotsLeft: "{n} spots left",
  oneSpotLeft: "1 spot left",
  duration: "Duration",
  groupEvent: "Group meeting",
  requiresApproval: "Requires confirmation",
  enterDetails: "Enter details",
  name: "Name",
  email: "Email",
  addGuests: "Add guests",
  guests: "Guest email(s)",
  guestPlaceholder: "Type an email and press Enter",
  guestHint: "Up to {max} guests. They get the invitation too.",
  removeGuest: "Remove {email}",
  location: "Location",
  yourPhone: "Your phone number",
  whereMeet: "Where should we meet?",
  selectOption: "Select an option",
  schedule: "Book meeting",
  requestSchedule: "Request meeting",
  scheduling: "Booking…",
  errName: "Enter your name.",
  errEmail: "Enter a valid email address.",
  errChoose: "Choose one.",
  errLocation: "Choose where to meet.",
  errAnswer: "Answer this question.",
  errPhone: "Enter your phone number.",
  errGuestMax: "You can add up to {max} guests.",
  taken: "This time was just taken.",
  networkErr: "Could not load times.",
  submitErr: "Something went wrong. Try again.",
  rateLimited: "Too many attempts. Wait a moment and try again.",
  botCheck: "Hyperbox could not check this browser. Refresh the page and try again.",
  retry: "Try again",
  linkOffTitle: "This link no longer works",
  linkOffDesc: "Ask {name} for a new link.",
  linkOffDescGeneric: "Ask the person who sent it for a new link.",
  linkUsedTitle: "This link was already used",
  linkUsedDesc: "A single-use link books one meeting. Ask {name} for a new one.",
  linkUsedDescGeneric: "A single-use link books one meeting. Ask for a new one.",
  notFound: "Page not found",
  notFoundDesc: "Check the link and try again.",
  loadErrTitle: "Could not load this page",
  loadErrDesc: "Check your connection and try again.",
  noEvents: "Nothing to book yet.",
  scheduled: "Your meeting is booked",
  scheduledDesc: "A calendar invitation was sent to {email}.",
  pendingTitle: "Waiting for {name} to confirm",
  pendingDesc: "You get an email at {email} when {name} confirms this time.",
  pendingPlace: "Details follow when {name} confirms.",
  canceledTitle: "This meeting is canceled",
  canceledDesc: "The meeting was removed from the calendar.",
  declinedTitle: "Request declined",
  declinedDesc: "{name} cannot meet at this time.",
  rescheduledNote: "Your meeting has a new time.",
  joinMeeting: "Join meeting",
  addToCal: "Add to calendar",
  googleCal: "Google",
  outlookCal: "Outlook",
  icsCal: "Other calendar (.ics)",
  needChange: "Need to make a change?",
  reschedule: "Reschedule",
  cancel: "Cancel",
  cancelTitle: "Cancel this meeting?",
  cancelDesc: "{name} gets an email that the meeting is off.",
  cancelReason: "Reason for canceling",
  optional: "optional",
  cancelPlaceholder: "Let {name} know why",
  confirmCancel: "Cancel meeting",
  canceling: "Canceling…",
  keepMeeting: "Keep meeting",
  formerTime: "Former time",
  confirm: "Confirm",
  rescheduling: "Rescheduling…",
  tooLateFallback: "This meeting can no longer be changed online.",
  tooLateEmail: "Email {name} to change it.",
  reason: "Reason",
  bookAgain: "Book another time",
  changeTime: "Change time",
  reasonYou: "Your reason",
  reasonHost: "{name}’s reason",
  noFreeTitleDays: "No free times in the next {n} days",
};

const SUPPORTED = new Set(["en", "de", "fr", "es", "ar"]);
let lang = "en";
let locale = "en";
let dict = EN;

export async function initI18n(explicit) {
  locale = explicit || navigator.language || "en";
  const base = locale.toLowerCase().split("-")[0];
  lang = SUPPORTED.has(base) ? base : "en";
  document.documentElement.lang = lang;
  document.documentElement.dir = lang === "ar" ? "rtl" : "ltr";
  if (lang !== "en") {
    try {
      const mod = await import(`./lang/${lang}.js`);
      dict = { ...EN, ...mod.default };
    } catch {
      dict = EN;
    }
  } else {
    dict = EN;
  }
}

export const getLocale = () => locale;
export const isRtl = () => lang === "ar";

export function t(key, vars) {
  let str = dict[key] ?? EN[key] ?? key;
  if (vars) for (const [k, v] of Object.entries(vars)) str = str.replaceAll(`{${k}}`, String(v));
  return str;
}
