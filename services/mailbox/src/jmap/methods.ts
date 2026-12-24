// The methods of this server: what the Hyperbox client calls, and no more. Any other method is
// `unknownMethod`.

import { changes, get, importEmails, query, set } from "./email.ts";
import { getMailboxes, queryMailboxes } from "./folders.ts";
import type { Method } from "./method.ts";
import { getIdentities, submit } from "./submission.ts";

const MAIL = "urn:ietf:params:jmap:mail";
const SUBMISSION = "urn:ietf:params:jmap:submission";

export const METHODS: ReadonlyMap<string, Method> = new Map([
  ["Mailbox/get", { capability: MAIL, run: getMailboxes }],
  ["Mailbox/query", { capability: MAIL, run: queryMailboxes }],
  ["Email/get", { capability: MAIL, run: get }],
  ["Email/query", { capability: MAIL, run: query }],
  ["Email/changes", { capability: MAIL, run: changes }],
  ["Email/set", { capability: MAIL, run: set }],
  ["Email/import", { capability: MAIL, run: importEmails }],
  ["Identity/get", { capability: SUBMISSION, run: getIdentities }],
  ["EmailSubmission/set", { capability: SUBMISSION, run: submit }],
]);
