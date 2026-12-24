// Email Sending in memory, with what the real one was seen to do: a raw message has one recipient
// and keeps its body, each message gets a new Message-ID and Date, a structured address object needs
// a name, and an attachment given as text is sent as that text.

type Addresses = string | EmailAddress | (string | EmailAddress)[];
type Raw = { from: string; to: string; raw: string | ReadableStream<Uint8Array> };
type Structured = Extract<Parameters<SendEmail["send"]>[0], { subject: string }>;

/** One message that left: what each recipient got. */
export interface Left {
  id: string;
  from: string;
  recipients: string[];
  /** Of a raw send: the message as it arrives, one character for each byte. */
  raw?: string;
  /** Of a structured send. */
  mail?: Structured;
}

const MB = 1024 * 1024;
const LISTED = /^(in-reply-to|references|thread-(index|topic)|list-[a-z-]+|precedence|auto-submitted|content-language|keywords|comments|importance|priority|sensitivity|organization|expires|reply-by|archived-at)$/i;

export function failure(code: string): Error {
  return Object.assign(new Error(`text of ${code} with an address, lina@example.com`), { code });
}

export class FakeEmail {
  left: Left[] = [];
  /** Runs before the message leaves and after it: a test makes it throw, wait, or look. */
  before: (message: Raw | Structured) => void | Promise<void> = () => {};
  after: (message: Raw | Structured) => void | Promise<void> = () => {};
  #address: string;

  constructor(address: string) {
    this.#address = address;
  }

  async send(message: Raw | Structured): Promise<{ messageId: string }> {
    await this.before(message);
    const id = `<cf${this.left.length + 1}.${"x".repeat(20)}@example.com>`;
    this.left.push({ id, ...("raw" in message ? await this.#raw(message, id) : this.#structured(message)) });
    await this.after(message);
    return { messageId: id };
  }

  async #raw({ from, to, raw }: Raw, id: string): Promise<Omit<Left, "id">> {
    const bytes = Buffer.from(typeof raw === "string" ? new TextEncoder().encode(raw) : await new Response(raw).arrayBuffer());
    if (typeof to !== "string" || !/^[^\s,<>]+@[^\s,<>]+$/.test(to)) throw failure("E_VALIDATION_ERROR");
    if (bytes.length > 25 * MB) throw failure("E_CONTENT_TOO_LARGE");
    const text = bytes.toString("latin1");
    const end = text.indexOf("\r\n\r\n") + 2;
    const head = text.slice(0, end);
    if (!/^from:/im.test(head) || !/^message-id:/im.test(head)) throw failure("E_FIELD_MISSING");
    this.#own(from);
    const without = head.replace(/^(message-id|date):.*\r\n([ \t].*\r\n)*/gim, "");
    const bcc = /^bcc:(.*)\r\n/im.exec(head)?.[1].split(",").map((a) => a.trim()) ?? [];
    return { from, recipients: [to, ...bcc], raw: `Message-ID: ${id}\r\nDate: Tue, 22 Dec 2026 13:17:53 +0000\r\n${without}${text.slice(end)}` };
  }

  #structured(mail: Structured): Omit<Left, "id"> {
    const list = (of: Addresses | undefined) => [of ?? []].flat().map((a) => {
      if (typeof a === "string") return a;
      if (typeof a.email !== "string" || typeof a.name !== "string" || a.name === "") throw new TypeError("Incorrect type for the 'name' field on 'EmailAddress'");
      return a.email;
    });
    const recipients = [mail.to, mail.cc, mail.bcc].flatMap(list);
    if (recipients.length === 0) throw new TypeError("the message has no recipient");
    if (typeof mail.subject !== "string") throw new TypeError("the message has no subject");
    if (recipients.length > 50) throw failure("E_TOO_MANY_RECIPIENTS");
    if (!mail.text && !mail.html) throw failure("E_VALIDATION_ERROR");
    let size = 0;
    for (const [name, value] of Object.entries(mail.headers ?? {})) {
      if (/^(from|to|cc|bcc|subject|reply-to)$/i.test(name)) throw failure("E_HEADER_USE_API_FIELD");
      if (!LISTED.test(name) && !/^x-[\w-]+$/i.test(name)) throw failure("E_VALIDATION_ERROR");
      if (value === "" || /[\r\n]/.test(value)) throw failure("E_HEADER_VALUE_INVALID");
      if (Buffer.byteLength(value) > 2048) throw failure("E_HEADER_VALUE_TOO_LONG");
      size += name.length + Buffer.byteLength(value) + 4;
    }
    if (size > 16 * 1024) throw failure("E_HEADERS_TOO_LARGE");
    if ((mail.attachments?.length ?? 0) > 32) throw failure("E_TOO_MANY_ATTACHMENTS");
    list(mail.replyTo);
    const [from] = list(mail.from);
    this.#own(from);
    return { from, recipients, mail: structuredClone(mail) };
  }

  #own(from: string): void {
    if (from.toLowerCase() !== this.#address.toLowerCase()) throw failure("E_SENDER_DOMAIN_NOT_AVAILABLE");
  }
}
