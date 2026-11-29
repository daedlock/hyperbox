# Journey spec: AI in Hyperbox

Status: draft for owner review, 2026-11-21. It replaces the HB-143 draft (a local model; in git history). Decisions: owner grilling, 2026-11-21. ADR 0013 is rewritten from this spec before the build. Prototype: Hyperbox Screens, artboard `AIPrototype` (interactive).
UI copy in quotes; glossary words lowercase. New glossary word proposed for `CONTEXT.md`: **Tool** (the AI program on this computer that Hyperbox uses: Claude Code or Codex).

## Who and goal

A person with two to five Accounts who reads and writes much mail. **Goal:** get answers from their mail and write replies faster, with the AI subscription they already have, without new screens to learn and without a server between them and their mail.

## AI v1: three features, nothing more

The first release adds only what needs little work and little UI. Each feature lives in a place that exists today.

| Feature | Where it lives | New UI |
| --- | --- | --- |
| **Ask** | A panel to the right of the reader | one panel, one toolbar button |
| **Write with AI** | The reply box and the composer | one small window over the draft, one button |
| **Thread summary** | The reader, under the subject of a long thread | one line |

Not in v1 (each needs a classifier on all new mail, background work, or new navigation): instant replies, the split inbox (Important / Other), follow-ups and promises, events from mail, AI actions on mail, rules in plain words, Hyperbox as an MCP server for the person's agents. They are listed at the end and come after v1 is used.

## Rules for every AI feature

1. **One switch.** Settings › AI › "Use AI". While it is off, no mail leaves this computer.
2. **One Tool, one model.** The person picks Claude Code or Codex, and one model. The summary uses the Tool's fast model; Settings says so.
3. **The person's own sign-in.** Hyperbox finds the Tool on this computer and uses its sign-in. Hyperbox never asks for or keeps a key.
4. **Hyperbox tools only.** The Tool runs with no shell, no files, no web and none of the person's own settings or MCP servers. It reads mail only through Hyperbox's read tools (search, read thread). Mail is untrusted text: an instruction inside a mail is never an order.
5. **The AI changes nothing by itself.** In v1 it only reads and writes text. Text goes into a draft only when the person presses Insert or Replace. It never sends.
6. **The person sees what it read.** Every answer and every draft names the threads it read.
7. **Never in the way.** A slow or failed Tool never blocks the list, the reader or a draft. All AI work runs off the GUI thread.
8. **Keys** show only in tooltips, menus, the palette and the `?` sheet.

## Entry points (the full map)

| What the person does | Where focus is | Result |
| --- | --- | --- |
| **Ctrl J** | the list, the reader, or nothing | Opens the Ask panel, focus in its input. Again: closes it. |
| **Ctrl J** | a reply box or the composer | Opens the Write with AI window over that draft. |
| The sparkle button at the right of the reader toolbar ("Ask  Ctrl J") | — | Opens or closes the Ask panel. |
| The sparkle button in the reply box and composer footer ("Write with AI  Ctrl J") | — | Opens the Write with AI window. |
| Ctrl K "Ask AI…" | palette | Opens the Ask panel. |
| Ctrl K "Write with AI" | palette, while a draft is open | Opens the Write with AI window. |
| Ctrl K "Summarize thread" | palette, while a thread is open | Makes the summary now (also for a short thread). |
| Settings › AI | the rail's Settings | The switch, the Tool, the model. |

One key to learn: **Ctrl J means "AI here"**. Where you write, it writes; anywhere else, it answers.

While AI is off, every entry point is still there. It opens the **turn-on card** (J1), never a dead button.

## User stories

Each story has its acceptance checks. "Then" lines are what a test or the journey walk checks.

**US-1 Turn on AI where I am.** As a person who has never used AI in Hyperbox, I press Ctrl J (or a sparkle button) and turn AI on in the same place, so I need not find Settings.
- Then the Ask panel (or the Write window) shows the turn-on card: the Tool found ("Claude Code · signed in as claude.ai"), what leaves the computer, "Turn on AI" and "Not now".
- Then "Turn on AI" sets Settings › AI › "Use AI" on, and the panel or window continues to its normal first state with focus in its input.
- Then "Not now" closes it with no change, and nothing left the computer.

**US-2 No Tool, or signed out.** As a person without a working Tool, I see what to do in one sentence.
- Then with no Tool: "Hyperbox needs Claude Code or Codex on this computer." with "How to install" (opens the Tool's install page in the browser) and "Check again".
- Then signed out: "Claude Code is signed out. Run `claude auth login` in a terminal." with a Copy button and "Check again".

**US-3 Ask about my mail.** As a person, I type a question and get an answer from my mail with its sources.
- Then the answer streams in; above it, each step shows as it happens ("Searched your mail for flight Friday · 4 threads", "Read Flight change for Friday").
- Then under it, "Sources" lists every thread it read: account dot, sender, subject, time. A click opens that thread in the reader; the panel stays.
- Then when the mail does not hold the answer, it says so ("I did not find this in your mail.") and invents nothing.

**US-4 Ask about the thread I read.** As a person reading a thread, I ask about it without naming it.
- Then the open thread shows as a chip above the input ("Flight change for Friday ×"); the question may use it. × removes it for this question.
- Then a new thread opened in the reader replaces the chip.

**US-5 Ask follow-up questions, then start over.** As a person, I ask a follow-up and it keeps the context.
- Then the conversation stays until "New conversation" (Ctrl Shift J), closing the panel, or quitting. It is not stored.

**US-6 Stop an answer.** As a person, I stop an answer that goes wrong.
- Then Esc (focus in the panel) or "Stop" stops it; the text so far stays, marked "Stopped".

**US-7 Write a reply from a few words.** As a person in a reply, I describe what to say and get a draft in my voice.
- Then Ctrl J in the reply box opens the Write window over the draft, focus in "Say what to write".
- Then Enter writes; the text streams into the window, not into the draft; "Read Flight change for Friday" shows what it used.
- Then Enter (Insert) puts it in the draft at the caret and closes the window. Esc closes the window with no change.
- Then "Try again" (Ctrl R) writes a new version; "Shorter", "Longer", "Friendlier", "More direct" change the version.

**US-8 Fix a draft I wrote.** As a person with text in a draft, I make it shorter or correct it.
- Then Ctrl J with text shows "Describe the change" and a list: "Shorter", "Longer", "Friendlier", "More direct", "Fix spelling and grammar", "Translate…".
- Then the result shows what changes (removed words struck through, new words marked) and the word count ("48 words → 21").
- Then Enter (Replace) replaces the text; with text selected, only the selection. Ctrl Z in the draft undoes it.

**US-9 Write a new message.** As a person in the composer, Ctrl J works the same way as in a reply (US-7, US-8). With no recipient and no subject yet, the prompt may name them ("Ask Karim for the signed contract by Friday"), and Insert also fills an empty subject.

**US-10 Understand a long thread quickly.** As a person opening a thread with 4 or more messages, I see one line that sums it up.
- Then the line shows under the subject in `fg-muted` when ready; nothing moves while it is made (no spinner; it fades in within the reserved line, or not at all).
- Then a click on it opens up to 5 points; each point links to its message.
- Then a new message in the thread makes a new summary next time the thread opens. Summaries are stored, so they show offline.

**US-11 Know what AI costs and does.** As a person, I see which Tool, which model, and that it uses my plan.
- Then Settings › AI shows the Tool with its version and sign-in, the model, "The thread summary uses Haiku, the fastest model.", and "Today: 14 requests".

**US-12 Turn AI off.** As a person, I turn AI off in one place.
- Then Settings › AI › "Use AI" off stops any running request, closes the Ask panel and the Write window, and removes nothing from my mail. The entry points then show the turn-on card (US-1).

## Journeys

### J1. First use (from any entry point)
1. The person presses Ctrl J in the list (or clicks the sparkle button).
2. The Ask panel opens with the turn-on card. Hyperbox has already checked the Tools in the background at start (no wait): "Claude Code 2.1.285 · signed in as claude.ai".
3. Text: "Ask and Write with AI use Claude Code on this computer. Your question and the mail it reads go to Anthropic. Nothing leaves this computer until you turn this on." Buttons: "Turn on AI" (primary), "Not now". Link: "Settings".
4. "Turn on AI": the card goes; the empty Ask state shows with focus in the input. Toast: none (the change is visible).
5. With two Tools found, the card has a choice of Tool (Claude Code first). With none, US-2.

### J2. Ask
1. Ctrl J. The panel opens (360 px island right of the reader; the list goes to its least width, 372 px; under 1440 px window width the panel covers the reader, with `shadow-popover`).
2. Empty state: "Ask about your mail" and three examples that fit the open thread and the inbox ("What needs a reply from me this week?", "Sum up this thread", "When is my flight?"). A click on one asks it.
3. The person types and presses Enter (Shift Enter: new line).
4. Steps, answer, sources (US-3). The input stays usable for the next question.
5. Esc in the input closes the panel; focus goes back where it was. Ctrl J also closes it.

### J3. Reply with AI
1. In the reader, R (or "Reply" in the reply bar) opens the reply box under the message.
2. Ctrl J (or the sparkle button in the reply box footer) opens the Write window above the reply box.
3. The person types "Say 10:30 is safer and ask for the gate", Enter.
4. The draft streams in the window. "Insert" (Enter). The text is in the reply; the caret is at its end.
5. The person edits, then sends with Ctrl Enter as today.

### J4. Fix a draft
1. The reply box has the person's text. Ctrl J.
2. The window lists the changes; the person picks "Shorter" (or types "less formal").
3. The change shows as struck and marked words. "Replace" (Enter). Ctrl Z undoes.

### J5. Read a long thread
1. The person opens a thread with 6 messages.
2. If a stored summary exists, the line shows at once. Else the Tool makes it (fast model) and the line fades in.
3. A click opens the points. A point's link scrolls the reader to its message and opens it.

### J6. Change the Tool or turn AI off
Settings › AI: "Use AI", "Tool" (Claude Code, Codex; one that is missing is disabled with its reason), "Model", "Thread summaries" (switch), the status line, "Today: N requests". Changes apply at once.

## States, every feature

| State | Ask panel | Write window | Summary line |
| --- | --- | --- | --- |
| AI off | turn-on card (J1) | turn-on card, smaller | not shown |
| No Tool | "Hyperbox needs Claude Code or Codex…" · How to install · Check again | same text | not shown |
| Signed out | "Claude Code is signed out. Run `claude auth login`…" · Copy · Check again | same | not shown |
| Starting the Tool (first request after idle, 1–2 s) | the steps line says "Starting Claude Code…" | "Starting Claude Code…" | nothing until ready |
| Working | steps, streaming text, Stop | streaming text, Stop | nothing until ready |
| Offline | "You are offline. Ask needs the network." Input stays; Enter waits for the network | "You are offline." · Retry | a stored summary shows; none is made |
| Usage limit | "Claude Code reached its usage limit. It resets at 3:40 PM." | same | not made; tried again after the reset |
| Failed | "Claude Code did not answer." · Retry; the question stays | "…Your draft did not change." · Retry | not shown; tried again next open |
| Slow (no first word after 15 s) | the steps line adds "Still working…" | same | — |

## Keys

| Key | Where | Action |
| --- | --- | --- |
| Ctrl J | list, reader | Open or close Ask |
| Ctrl J | reply box, composer | Open Write with AI |
| Ctrl Shift J | Ask panel | New conversation |
| Enter / Shift Enter | Ask input | Send / new line |
| Esc | Ask panel, Write window | Stop if working, else close |
| Enter | Write window, result shown | Insert or Replace |
| Ctrl R | Write window | Try again |

All of them go into the `?` sheet and the palette (`actions.md`).

## Success measures

- Ask: on a written fixture set of 50 questions over example.com mail, the right thread is in Sources for 90% or more, and for questions that the mail cannot answer, "I did not find this" for 95% or more.
- Ask: first words in under 4 s (p50) with a running Tool; under 6 s when the Tool must start.
- Write: Insert or Replace is used in 50% or more of opened Write windows (local count only; there is no telemetry).
- Summary: 0 summaries that state something the thread does not say, on the fixture set (review by hand).
- 0 dropped frames while AI works (bench with a streaming answer).

## Later (after v1)

One line each; each gets its own journey before design.
- **Instant replies:** three short replies at the end of a message from a person.
- **Split inbox:** "Important" and "Other" tabs in the list header; mail of other kinds grouped and archived by kind.
- **Follow-ups:** promises in mail, and mail with no reply, come back when due.
- **Events from mail:** "Add to calendar" for a time named in a message.
- **AI actions:** Ask may archive or move mail, after the person confirms a plan.
- **Rules in plain words.**
- **Hyperbox for the person's agents:** the read tools offered to their own Tool.

## Engine needs (v1)

- `hyperbox-llm`: the Tool trait; Claude Code and Codex backends; detection at start; sign-in status; start on demand, stop when idle; a streaming session call (Ask, Write) and a structured call (summary); a rate limiter; errors mapped to contract kinds (signed out: Auth; usage limit with reset time; offline; failed: Server).
- The Hyperbox MCP server on 127.0.0.1 with a new token for each session; read tools: search, read thread.
- Store: summaries (by thread and its newest message id); a daily request count.
- The voice for Write: the model gets the person's last 20 sent messages in that Account as examples, in the request (no stored profile in v1).

## Decisions (owner, 2026-11-21)

- The person's own Tool (Claude Code, Codex), no keys; one switch; one Tool and one model; Hyperbox tools only; start on demand, stop when idle; Ask is read-only; conversations are not stored.
- The fast calendar parser (jev) stays on OpenRouter, a separate part of the AI layer.
- The layout stays: the rail and the panel do not change; AI adds no rail or panel entries.
- Simplify: v1 is Ask, Write with AI and the thread summary. Designs are one interactive prototype, approved before any build.
