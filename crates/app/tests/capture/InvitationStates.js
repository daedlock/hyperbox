// The states of the HB-264 InvitationStates board (Hyperbox Screens),
// as the capture driver feeds them to InvitationCard. Made with that script; do not edit.
.pragma library

var states = [
 {
  "key": "request",
  "label": "A new invitation",
  "card": {
   "mon": "Nov",
   "day": "21",
   "title": "Design review: calendar sync",
   "when": "Friday, November 21 · 2–3 PM",
   "place": "Room 4",
   "video": "Google Meet",
   "who": "**Lina Haddad** invited you and 3 others",
   "calendar": {
    "tone": 2,
    "text": "Team · Fastmail"
   },
   "agenda": {
    "day": "Fri, Nov 21",
    "from": 13,
    "to": 17,
    "px": 36,
    "events": [
     {
      "title": "Lunch with Dalia",
      "time": "1 – 1:45 PM",
      "start": 13,
      "end": 13.75,
      "tone": 1
     },
     {
      "title": "Design review: calendar sync",
      "time": "2 – 3 PM",
      "start": 14,
      "end": 15,
      "tone": 2,
      "response": "none",
      "pending": false
     },
     {
      "title": "Deploy window",
      "time": "3:30 – 4:30 PM",
      "start": 15.5,
      "end": 16.5,
      "tone": 3,
      "shade": 2
     }
    ]
   }
  }
 },
 {
  "key": "conflict",
  "label": "Same time as another event",
  "card": {
   "mon": "Nov",
   "day": "21",
   "title": "Design review: calendar sync",
   "when": "Friday, November 21 · 2–3 PM",
   "place": "Room 4",
   "video": "Google Meet",
   "who": "**Lina Haddad** invited you and 3 others",
   "calendar": {
    "tone": 2,
    "text": "Team · Fastmail"
   },
   "agenda": {
    "day": "Fri, Nov 21",
    "from": 13,
    "to": 17,
    "px": 44,
    "events": [
     {
      "title": "Lunch with Dalia",
      "time": "1 – 1:45 PM",
      "start": 13,
      "end": 13.75,
      "tone": 1
     },
     {
      "title": "1:1 with Omar",
      "time": "2:30 – 3 PM",
      "start": 14.5,
      "end": 15,
      "tone": 2,
      "cols": 2,
      "col": 1
     },
     {
      "title": "Design review: calendar sync",
      "time": "2 – 3 PM",
      "start": 14,
      "end": 15,
      "tone": 2,
      "response": "none",
      "pending": false,
      "cols": 2,
      "col": 0
     },
     {
      "title": "Deploy window",
      "time": "3:30 – 4:30 PM",
      "start": 15.5,
      "end": 16.5,
      "tone": 3,
      "shade": 2
     }
    ]
   },
   "conflict": "Same time as “1:1 with Omar”"
  }
 },
 {
  "key": "keyboard",
  "label": "Keyboard focus on Yes",
  "card": {
   "mon": "Nov",
   "day": "21",
   "title": "Design review: calendar sync",
   "when": "Friday, November 21 · 2–3 PM",
   "place": "Room 4",
   "video": "Google Meet",
   "who": "**Lina Haddad** invited you and 3 others",
   "calendar": {
    "tone": 2,
    "text": "Team · Fastmail"
   },
   "agenda": {
    "day": "Fri, Nov 21",
    "from": 13,
    "to": 17,
    "px": 36,
    "events": [
     {
      "title": "Lunch with Dalia",
      "time": "1 – 1:45 PM",
      "start": 13,
      "end": 13.75,
      "tone": 1
     },
     {
      "title": "Design review: calendar sync",
      "time": "2 – 3 PM",
      "start": 14,
      "end": 15,
      "tone": 2,
      "response": "none",
      "pending": false
     },
     {
      "title": "Deploy window",
      "time": "3:30 – 4:30 PM",
      "start": 15.5,
      "end": 16.5,
      "tone": 3,
      "shade": 2
     }
    ]
   },
   "focus": "yes"
  }
 },
 {
  "key": "sending",
  "label": "Answer sending",
  "card": {
   "mon": "Nov",
   "day": "21",
   "title": "Design review: calendar sync",
   "when": "Friday, November 21 · 2–3 PM",
   "place": "Room 4",
   "video": "Google Meet",
   "who": "**Lina Haddad** invited you and 3 others",
   "calendar": {
    "tone": 2,
    "text": "Team · Fastmail"
   },
   "agenda": {
    "day": "Fri, Nov 21",
    "from": 13,
    "to": 17,
    "px": 36,
    "events": [
     {
      "title": "Lunch with Dalia",
      "time": "1 – 1:45 PM",
      "start": 13,
      "end": 13.75,
      "tone": 1
     },
     {
      "title": "Design review: calendar sync",
      "time": "2 – 3 PM",
      "start": 14,
      "end": 15,
      "tone": 2,
      "response": "accepted",
      "pending": true
     },
     {
      "title": "Deploy window",
      "time": "3:30 – 4:30 PM",
      "start": 15.5,
      "end": 16.5,
      "tone": 3,
      "shade": 2
     }
    ]
   },
   "answer": "yes",
   "status": {
    "icon": "spinner",
    "tone": "busy",
    "text": "Sending…"
   }
  }
 },
 {
  "key": "sent",
  "label": "Answer sent",
  "card": {
   "mon": "Nov",
   "day": "21",
   "title": "Design review: calendar sync",
   "when": "Friday, November 21 · 2–3 PM",
   "place": "Room 4",
   "video": "Google Meet",
   "who": "**Lina Haddad** invited you and 3 others",
   "calendar": {
    "tone": 2,
    "text": "Team · Fastmail"
   },
   "agenda": {
    "day": "Fri, Nov 21",
    "from": 13,
    "to": 17,
    "px": 36,
    "events": [
     {
      "title": "Lunch with Dalia",
      "time": "1 – 1:45 PM",
      "start": 13,
      "end": 13.75,
      "tone": 1
     },
     {
      "title": "Design review: calendar sync",
      "time": "2 – 3 PM",
      "start": 14,
      "end": 15,
      "tone": 2,
      "response": "accepted",
      "pending": false
     },
     {
      "title": "Deploy window",
      "time": "3:30 – 4:30 PM",
      "start": 15.5,
      "end": 16.5,
      "tone": 3,
      "shade": 2
     }
    ]
   },
   "answer": "yes",
   "status": {
    "icon": "check",
    "tone": "success",
    "text": "Sent to Lina Haddad"
   }
  }
 },
 {
  "key": "offline",
  "label": "Answer offline",
  "card": {
   "mon": "Nov",
   "day": "21",
   "title": "Design review: calendar sync",
   "when": "Friday, November 21 · 2–3 PM",
   "place": "Room 4",
   "video": "Google Meet",
   "who": "**Lina Haddad** invited you and 3 others",
   "calendar": {
    "tone": 2,
    "text": "Team · Fastmail"
   },
   "agenda": {
    "day": "Fri, Nov 21",
    "from": 13,
    "to": 17,
    "px": 36,
    "events": [
     {
      "title": "Lunch with Dalia",
      "time": "1 – 1:45 PM",
      "start": 13,
      "end": 13.75,
      "tone": 1
     },
     {
      "title": "Design review: calendar sync",
      "time": "2 – 3 PM",
      "start": 14,
      "end": 15,
      "tone": 2,
      "response": "tentative",
      "pending": true
     },
     {
      "title": "Deploy window",
      "time": "3:30 – 4:30 PM",
      "start": 15.5,
      "end": 16.5,
      "tone": 3,
      "shade": 2
     }
    ]
   },
   "answer": "maybe",
   "status": {
    "icon": "wifi-off",
    "text": "Sends when you are online"
   }
  }
 },
 {
  "key": "failed",
  "label": "Answer refused",
  "card": {
   "mon": "Nov",
   "day": "21",
   "title": "Design review: calendar sync",
   "when": "Friday, November 21 · 2–3 PM",
   "place": "Room 4",
   "video": "Google Meet",
   "who": "**Lina Haddad** invited you and 3 others",
   "calendar": {
    "tone": 2,
    "text": "Team · Fastmail"
   },
   "agenda": {
    "day": "Fri, Nov 21",
    "from": 13,
    "to": 17,
    "px": 36,
    "events": [
     {
      "title": "Lunch with Dalia",
      "time": "1 – 1:45 PM",
      "start": 13,
      "end": 13.75,
      "tone": 1
     },
     {
      "title": "Design review: calendar sync",
      "time": "2 – 3 PM",
      "start": 14,
      "end": 15,
      "tone": 2,
      "response": "accepted",
      "pending": false
     },
     {
      "title": "Deploy window",
      "time": "3:30 – 4:30 PM",
      "start": 15.5,
      "end": 16.5,
      "tone": 3,
      "shade": 2
     }
    ]
   },
   "answer": "yes",
   "openCal": true,
   "status": {
    "icon": "alert",
    "tone": "danger",
    "text": "Not sent. Fastmail refused the answer."
   }
  }
 },
 {
  "key": "answered",
  "label": "Answered in another app",
  "card": {
   "mon": "Nov",
   "day": "21",
   "title": "Design review: calendar sync",
   "when": "Friday, November 21 · 2–3 PM",
   "place": "Room 4",
   "video": "Google Meet",
   "who": "**Lina Haddad** invited you and 3 others",
   "calendar": {
    "tone": 2,
    "text": "Team · Fastmail"
   },
   "agenda": {
    "day": "Fri, Nov 21",
    "from": 13,
    "to": 17,
    "px": 36,
    "events": [
     {
      "title": "Lunch with Dalia",
      "time": "1 – 1:45 PM",
      "start": 13,
      "end": 13.75,
      "tone": 1
     },
     {
      "title": "Design review: calendar sync",
      "time": "2 – 3 PM",
      "start": 14,
      "end": 15,
      "tone": 2,
      "response": "accepted",
      "pending": false
     },
     {
      "title": "Deploy window",
      "time": "3:30 – 4:30 PM",
      "start": 15.5,
      "end": 16.5,
      "tone": 3,
      "shade": 2
     }
    ]
   },
   "answer": "yes",
   "status": {
    "icon": "check",
    "text": "You answered in another app"
   }
  }
 },
 {
  "key": "past",
  "label": "The event has ended",
  "card": {
   "mon": "Nov",
   "day": "21",
   "title": "Design review: calendar sync",
   "when": "Friday, November 21 · 2–3 PM",
   "place": "Room 4",
   "video": "Google Meet",
   "who": "**Lina Haddad** invited you and 3 others",
   "calendar": {
    "tone": 2,
    "text": "Team · Fastmail"
   },
   "agenda": {
    "day": "Fri, Nov 21",
    "from": 13,
    "to": 17,
    "px": 36,
    "events": [
     {
      "title": "Lunch with Dalia",
      "time": "1 – 1:45 PM",
      "start": 13,
      "end": 13.75,
      "tone": 1,
      "past": true
     },
     {
      "title": "Design review: calendar sync",
      "time": "2 – 3 PM",
      "start": 14,
      "end": 15,
      "tone": 2,
      "response": "none",
      "pending": false,
      "past": true
     },
     {
      "title": "Deploy window",
      "time": "3:30 – 4:30 PM",
      "start": 15.5,
      "end": 16.5,
      "tone": 3,
      "shade": 2,
      "past": true
     }
    ]
   },
   "disabled": true,
   "status": {
    "icon": "clock",
    "text": "This event has ended."
   }
  }
 },
 {
  "key": "update",
  "label": "The organizer changed it",
  "card": {
   "mon": "Nov",
   "day": "21",
   "title": "Design review: calendar sync",
   "when": "Friday, November 21 · 2–3 PM",
   "place": "Room 6",
   "video": "Google Meet",
   "who": "**Lina Haddad** invited you and 3 others",
   "calendar": {
    "tone": 2,
    "text": "Team · Fastmail"
   },
   "agenda": {
    "day": "Fri, Nov 21",
    "from": 13,
    "to": 17,
    "px": 36,
    "events": [
     {
      "title": "Lunch with Dalia",
      "time": "1 – 1:45 PM",
      "start": 13,
      "end": 13.75,
      "tone": 1
     },
     {
      "title": "Design review: calendar sync",
      "time": "2 – 3 PM",
      "start": 14,
      "end": 15,
      "tone": 2,
      "response": "none",
      "pending": false
     },
     {
      "title": "Deploy window",
      "time": "3:30 – 4:30 PM",
      "start": 15.5,
      "end": 16.5,
      "tone": 3,
      "shade": 2
     }
    ]
   },
   "notice": {
    "icon": "info",
    "text": "**Lina Haddad** changed this event. Answer again."
   }
  }
 },
 {
  "key": "older",
  "label": "An older update",
  "card": {
   "mon": "Nov",
   "day": "21",
   "title": "Design review: calendar sync",
   "when": "Friday, November 21 · 2–3 PM",
   "place": "Room 4",
   "video": "Google Meet",
   "who": "**Lina Haddad** invited you and 3 others",
   "calendar": {
    "tone": 2,
    "text": "Team · Fastmail"
   },
   "agenda": {
    "day": "Fri, Nov 21",
    "from": 13,
    "to": 17,
    "px": 36,
    "events": [
     {
      "title": "Lunch with Dalia",
      "time": "1 – 1:45 PM",
      "start": 13,
      "end": 13.75,
      "tone": 1
     },
     {
      "title": "Design review: calendar sync",
      "time": "2 – 3 PM",
      "start": 14,
      "end": 15,
      "tone": 2,
      "response": "accepted",
      "pending": false
     },
     {
      "title": "Deploy window",
      "time": "3:30 – 4:30 PM",
      "start": 15.5,
      "end": 16.5,
      "tone": 3,
      "shade": 2
     }
    ]
   },
   "answer": "yes",
   "notice": {
    "icon": "info",
    "text": "A newer update came later. This is the event as it is now."
   }
  }
 },
 {
  "key": "organizer",
  "label": "A new organizer",
  "card": {
   "mon": "Nov",
   "day": "21",
   "title": "Design review: calendar sync",
   "when": "Friday, November 21 · 2–3 PM",
   "place": "Room 4",
   "video": "Google Meet",
   "who": "**Omar Farouk** invited you and 3 others",
   "calendar": {
    "tone": 2,
    "text": "Team · Fastmail"
   },
   "agenda": {
    "day": "Fri, Nov 21",
    "from": 13,
    "to": 17,
    "px": 36,
    "events": [
     {
      "title": "Lunch with Dalia",
      "time": "1 – 1:45 PM",
      "start": 13,
      "end": 13.75,
      "tone": 1
     },
     {
      "title": "Design review: calendar sync",
      "time": "2 – 3 PM",
      "start": 14,
      "end": 15,
      "tone": 2,
      "response": "none",
      "pending": false
     },
     {
      "title": "Deploy window",
      "time": "3:30 – 4:30 PM",
      "start": 15.5,
      "end": 16.5,
      "tone": 3,
      "shade": 2
     }
    ]
   },
   "notice": {
    "icon": "info",
    "text": "**Omar Farouk** is now the organizer of this event."
   }
  }
 },
 {
  "key": "delegate",
  "label": "Sent by a delegate",
  "card": {
   "mon": "Nov",
   "day": "21",
   "title": "Design review: calendar sync",
   "when": "Friday, November 21 · 2–3 PM",
   "place": "Room 4",
   "video": "Google Meet",
   "who": "**Lina Haddad** invited you and 3 others",
   "calendar": {
    "tone": 2,
    "text": "Team · Fastmail"
   },
   "agenda": {
    "day": "Fri, Nov 21",
    "from": 13,
    "to": 17,
    "px": 36,
    "events": [
     {
      "title": "Lunch with Dalia",
      "time": "1 – 1:45 PM",
      "start": 13,
      "end": 13.75,
      "tone": 1
     },
     {
      "title": "Design review: calendar sync",
      "time": "2 – 3 PM",
      "start": 14,
      "end": 15,
      "tone": 2,
      "response": "none",
      "pending": false
     },
     {
      "title": "Deploy window",
      "time": "3:30 – 4:30 PM",
      "start": 15.5,
      "end": 16.5,
      "tone": 3,
      "shade": 2
     }
    ]
   },
   "sentBy": "Sent by **Sara Nabil** on behalf of Lina Haddad"
  }
 },
 {
  "key": "series",
  "label": "A series",
  "card": {
   "mon": "Nov",
   "day": "24",
   "title": "Weekly sync",
   "when": "Mondays · 10–10:30 AM",
   "place": "Garden room",
   "video": null,
   "who": "**Lina Haddad** invited you and 6 others",
   "calendar": {
    "tone": 2,
    "text": "Team · Fastmail"
   },
   "repeat": "Every Monday from November 24",
   "answer": "yes",
   "status": {
    "icon": "check",
    "tone": "success",
    "text": "Sent. Your answer is for every Monday."
   },
   "agenda": {
    "day": "Mon, Nov 24",
    "from": 9,
    "to": 12,
    "px": 44,
    "events": [
     {
      "title": "Planning",
      "time": "9 – 9:45 AM",
      "start": 9,
      "end": 9.75,
      "tone": 2
     },
     {
      "title": "Weekly sync",
      "time": "10 – 10:30 AM",
      "start": 10,
      "end": 10.5,
      "tone": 2,
      "response": "accepted"
     },
     {
      "title": "Focus: sync engine",
      "time": "10:45 AM – 12 PM",
      "start": 10.75,
      "end": 12,
      "tone": 3
     }
    ]
   }
  }
 },
 {
  "key": "cancel",
  "label": "Cancelled",
  "card": {
   "mon": "Nov",
   "day": "21",
   "title": "Design review: calendar sync",
   "when": "Friday, November 21 · 2–3 PM",
   "place": "Room 4",
   "video": null,
   "who": "**Lina Haddad** and 3 others",
   "calendar": null,
   "agenda": {
    "day": "Fri, Nov 21",
    "from": 13,
    "to": 17,
    "px": 36,
    "events": [
     {
      "title": "Lunch with Dalia",
      "time": "1 – 1:45 PM",
      "start": 13,
      "end": 13.75,
      "tone": 1
     },
     {
      "title": "Deploy window",
      "time": "3:30 – 4:30 PM",
      "start": 15.5,
      "end": 16.5,
      "tone": 3,
      "shade": 2
     }
    ]
   },
   "cancelled": true,
   "bar": false,
   "notice": {
    "icon": "x",
    "text": "**Lina Haddad** cancelled this event. It is removed from your calendar."
   }
  }
 },
 {
  "key": "reply",
  "label": "An answer to your event",
  "card": {
   "mon": "Nov",
   "day": "21",
   "title": "Design review: calendar sync",
   "when": "Friday, November 21 · 2–3 PM",
   "place": "Room 4",
   "video": null,
   "who": null,
   "calendar": {
    "tone": 2,
    "text": "Team · Fastmail"
   },
   "agenda": {
    "day": "Fri, Nov 21",
    "from": 13,
    "to": 17,
    "px": 36,
    "events": [
     {
      "title": "Lunch with Dalia",
      "time": "1 – 1:45 PM",
      "start": 13,
      "end": 13.75,
      "tone": 1
     },
     {
      "title": "Design review: calendar sync",
      "time": "2 – 3 PM",
      "start": 14,
      "end": 15,
      "tone": 2,
      "response": "accepted",
      "pending": false
     },
     {
      "title": "Deploy window",
      "time": "3:30 – 4:30 PM",
      "start": 15.5,
      "end": 16.5,
      "tone": 3,
      "shade": 2
     }
    ]
   },
   "reply": true,
   "notice": {
    "icon": "check",
    "tone": "success",
    "text": "**Omar Farouk** said yes."
   },
   "tally": [
    [
     "3",
     "yes"
    ],
    [
     "1",
     "maybe"
    ],
    [
     "1",
     "no answer"
    ]
   ]
  }
 },
 {
  "key": "cannot",
  "label": "This calendar cannot answer",
  "card": {
   "mon": "Nov",
   "day": "21",
   "title": "Design review: calendar sync",
   "when": "Friday, November 21 · 2–3 PM",
   "place": "Room 4",
   "video": "Google Meet",
   "who": "**Lina Haddad** invited you and 3 others",
   "calendar": {
    "tone": 2,
    "text": "Team · Fastmail"
   },
   "agenda": {
    "day": "Fri, Nov 21",
    "from": 13,
    "to": 17,
    "px": 36,
    "events": [
     {
      "title": "Lunch with Dalia",
      "time": "1 – 1:45 PM",
      "start": 13,
      "end": 13.75,
      "tone": 1
     },
     {
      "title": "Design review: calendar sync",
      "time": "2 – 3 PM",
      "start": 14,
      "end": 15,
      "tone": 2,
      "response": "none",
      "pending": false
     },
     {
      "title": "Deploy window",
      "time": "3:30 – 4:30 PM",
      "start": 15.5,
      "end": 16.5,
      "tone": 3,
      "shade": 2
     }
    ]
   },
   "disabled": true,
   "status": {
    "icon": "info",
    "text": "Hyperbox cannot send an answer to this invitation."
   }
  }
 },
 {
  "key": "notvouched",
  "label": "Sender not confirmed",
  "card": {
   "slim": true,
   "icon": "shield-off",
   "tone": "warning",
   "text": "Hyperbox cannot confirm that this invitation is from its organizer.",
   "sub": "Your calendar is not changed. The invitation file is under the message."
  }
 },
 {
  "key": "notinvited",
  "label": "Not invited",
  "card": {
   "slim": true,
   "icon": "info",
   "text": "This invitation is for other people. You are not a guest.",
   "sub": "Your calendar is not changed."
  }
 },
 {
  "key": "unreadable",
  "label": "Cannot read",
  "card": {
   "slim": true,
   "icon": "info",
   "text": "Hyperbox cannot read this invitation.",
   "sub": "The invitation file is under the message."
  }
 }
]
