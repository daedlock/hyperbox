import type { Mailbox } from "./mailbox.ts";

export interface Env {
  /** The raw messages, by blob id (blobs.ts). */
  MAIL: R2Bucket;
  BOX: DurableObjectNamespace<Mailbox>;
  EMAIL: SendEmail;
  /** The mailbox's address: the user name of the sign-in. */
  MAILBOX_ADDRESS: string;
  MAILBOX_PASSWORD: string;
  /** Only while Hyperbox removes the mailbox (removal.ts): the set-up and an update do not have it. */
  MAILBOX_REMOVAL?: string;
}

/**
 * The one mailbox of this Worker. Its name is fixed, not the address: a new address must open the
 * same mail.
 */
export function mailbox(env: Env) {
  return env.BOX.get(env.BOX.idFromName("mailbox"));
}
