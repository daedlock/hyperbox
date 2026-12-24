// The session resource (RFC 8620 §2) and the limits it promises.

import { VERSION } from "../version.ts";

/** The one JMAP account: its name is not the address, which can change. */
export const ACCOUNT = "mailbox";

/** Emails in one `/get` or `/changes`: 200 header sections stay under the 32 MB that the app reads. */
export const MAX_OBJECTS_IN_GET = 200;
export const MAX_OBJECTS_IN_SET = 500;
export const MAX_CALLS = 16;
export const MAX_REQUEST = 1024 * 1024;
/** Twice what Email Sending takes, and half of what a Worker takes in one request. */
export const MAX_UPLOAD = 50 * 1024 * 1024;

/** The session changes only with the Worker's version. */
export const SESSION_STATE = `v${VERSION}`;

/** What each capability says of the server, and of the account. A request names the ones it uses. */
export const CAPABILITIES: Record<string, { server: object; account?: object }> = {
  "urn:ietf:params:jmap:core": {
    server: {
      maxSizeUpload: MAX_UPLOAD,
      maxConcurrentUpload: 4,
      maxSizeRequest: MAX_REQUEST,
      maxConcurrentRequests: 8,
      maxCallsInRequest: MAX_CALLS,
      maxObjectsInGet: MAX_OBJECTS_IN_GET,
      maxObjectsInSet: MAX_OBJECTS_IN_SET,
      collationAlgorithms: [],
    },
  },
  "urn:ietf:params:jmap:mail": {
    server: {},
    account: {
      maxMailboxesPerEmail: null,
      maxMailboxDepth: 1,
      maxSizeMailboxName: 100,
      maxSizeAttachmentsPerEmail: MAX_UPLOAD,
      emailQuerySortOptions: ["receivedAt"],
      mayCreateTopLevelMailbox: false,
    },
  },
  "urn:ietf:params:jmap:submission": { server: {}, account: { maxDelayedSend: 0, submissionExtensions: {} } },
};

export function session(origin: string, address: string): object {
  const entries = Object.entries(CAPABILITIES);
  const ofAccount = entries.filter(([, c]) => c.account);
  return {
    capabilities: Object.fromEntries(entries.map(([name, c]) => [name, c.server])),
    accounts: {
      [ACCOUNT]: {
        name: address,
        isPersonal: true,
        isReadOnly: false,
        accountCapabilities: Object.fromEntries(ofAccount.map(([name, c]) => [name, c.account])),
      },
    },
    primaryAccounts: Object.fromEntries(ofAccount.map(([name]) => [name, ACCOUNT])),
    username: address,
    apiUrl: `${origin}/jmap/`,
    downloadUrl: `${origin}/jmap/download/{accountId}/{blobId}/{name}?type={type}`,
    uploadUrl: `${origin}/jmap/upload/{accountId}/`,
    eventSourceUrl: `${origin}/jmap/eventsource/?types={types}&closeafter={closeafter}&ping={ping}`,
    state: SESSION_STATE,
  };
}
