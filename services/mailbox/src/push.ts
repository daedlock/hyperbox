// The EventSource (RFC 8620 §7.3): each open stream hears of every change after it opened.

import { ACCOUNT } from "./jmap/session.ts";

/** Streams open at once: one for each device. Past it the oldest is closed. */
const MAX_STREAMS = 32;
/** The seconds between pings that a client can ask for. */
const MIN_PING = 5;
const MAX_PING = 900;
/** Events that wait for a slow client; the last state says all that the ones before it said. */
const QUEUE = 8;

/** The mail and the calendar have a change sequence each: who reads one does not hear of the other. */
export interface States {
  mail: string;
  calendar: string;
}

/** The state that each type changes with. */
const TYPES: Record<string, keyof States> = { Email: "mail", Mailbox: "mail", Thread: "mail", CalendarEvent: "calendar" };

interface Stream {
  controller: ReadableStreamDefaultController<Uint8Array>;
  types: string[];
  closeAfterState: boolean;
  /** The states that the client knows; an empty one is not known. */
  heard: States;
  timer?: ReturnType<typeof setInterval>;
  /** A state that found the queue full goes out when the client reads again. */
  owed: States | null;
  /** The last ping found the queue full too. */
  stuck: boolean;
}

export class Streams {
  #open = new Set<Stream>();

  get size(): number {
    return this.#open.size;
  }

  /**
   * Opens a stream. It is in the set before this returns, so no change falls between the answer
   * and the first event. `states`: the current ones, for a client that names the last it heard.
   */
  open(req: Request, states: States): Response {
    const query = new URL(req.url).searchParams;
    const wanted = (query.get("types") ?? "*").split(",");
    const ping = Number(query.get("ping") ?? "0");
    if (!Number.isInteger(ping) || ping < 0) return new Response(null, { status: 400 });
    const seconds = Math.min(Math.max(ping, MIN_PING), MAX_PING);
    let stream: Stream;
    const body = new ReadableStream<Uint8Array>(
      {
        start: (controller) => {
          stream = {
            controller,
            types: Object.keys(TYPES).filter((t) => wanted.includes("*") || wanted.includes(t)),
            closeAfterState: query.get("closeafter") === "state",
            heard: heardOf(req.headers.get("last-event-id")) ?? states,
            owed: null,
            stuck: false,
          };
          this.#open.add(stream);
          this.#send(stream, ": open\n\n");
          if (ping > 0) stream.timer = setInterval(() => this.#ping(stream, seconds), seconds * 1000);
          this.#tell(stream, states);
        },
        pull: () => {
          if (stream.owed !== null) this.#tell(stream, stream.owed);
        },
        cancel: () => this.#drop(stream),
      },
      new CountQueuingStrategy({ highWaterMark: QUEUE }),
    );
    if (this.#open.size > MAX_STREAMS) this.#close(this.#open.values().next().value as Stream);
    return new Response(body, { headers: { "content-type": "text/event-stream", "cache-control": "no-store" } });
  }

  /** Says the states to every stream that does not know them. */
  tell(states: States): void {
    for (const stream of [...this.#open]) this.#tell(stream, states);
  }

  #tell(stream: Stream, states: States): void {
    const news = stream.types.filter((t) => stream.heard[TYPES[t]] !== states[TYPES[t]]);
    if (news.length === 0) return;
    if ((stream.controller.desiredSize ?? 0) <= 0) {
      stream.owed = states;
      return;
    }
    stream.owed = null;
    stream.heard = states;
    const changed = { [ACCOUNT]: Object.fromEntries(news.map((t) => [t, states[TYPES[t]]])) };
    this.#send(stream, `event: state\nid: ${states.mail}.${states.calendar}\ndata: ${JSON.stringify({ "@type": "StateChange", changed })}\n\n`);
    if (stream.closeAfterState) this.#close(stream);
  }

  /** A client that reads nothing between two pings is gone. */
  #ping(stream: Stream, seconds: number): void {
    if ((stream.controller.desiredSize ?? 0) > 0) {
      stream.stuck = false;
      this.#send(stream, `event: ping\ndata: ${JSON.stringify({ interval: seconds })}\n\n`);
    } else if (stream.stuck) {
      this.#close(stream);
    } else {
      stream.stuck = true;
    }
  }

  #send(stream: Stream, text: string): void {
    try {
      stream.controller.enqueue(new TextEncoder().encode(text));
    } catch {
      this.#drop(stream);
    }
  }

  #close(stream: Stream): void {
    this.#drop(stream);
    try {
      stream.controller.close();
    } catch {
      // The client closed it first.
    }
  }

  #drop(stream: Stream): void {
    if (stream.timer) clearInterval(stream.timer);
    this.#open.delete(stream);
  }
}

/** The states in the id of an event. One of an earlier version has the mail only, so the client hears of the calendar. */
function heardOf(id: string | null): States | null {
  if (!id) return null;
  const [mail, calendar = ""] = id.split(".");
  return { mail, calendar };
}
