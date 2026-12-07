# 0013: One LLM layer for every feature

Date: 2026-11-13. Status: proposed. First user: calendar natural language (`product/journeys/calendar.md` rule 8).

**Replaced in part** (2026-12-07): generative AI work (writing text, structured answers) runs the person's own AI tool, not OpenRouter: see 0024. The calendar classifier (jev on OpenRouter) below stays.

## Context
The owner wants fast, cheap models in many features, starting with "Lunch with Lina fri 1pm" in the calendar quick card. The first model is jev: a fast (under 300 ms) classifier on OpenRouter. It takes a long prompt and returns scores for preset options. It does not write free text. Hyperbox promises no third-party server between the user and their mail.

## Decision
- **Crate `hyperbox-llm`** with a trait `Llm`: `classify(prompt, options) -> Vec<(option, score)>`. One implementation for OpenRouter (reqwest, rustls) and a fake for tests. A generative `extract` call is added only when a feature needs one.
- **Candidates, then scores.** A feature makes the options locally, and the model only ranks them. For the calendar, a local parser splits the phrase and makes candidates (dates, times, durations, the person among composer people, the Calendar); jev scores them. Simple phrases ("fri 1pm") need no network.
- **Data rule.** Only the text that the user typed for the feature, plus today's date and the time zone, leave the PC. Never mail, never addresses. Each feature is off by default; Settings names the service that gets the text.
- **Keys.** Development only: `OPENROUTER_API_KEY` and `HYPERBOX_LLM_MODEL` in `.env` (git-ignored). The release key decision comes later.
- **Errors** map to the contract kinds; a slow or failed call falls back to the local parser at once, never blocks the card.

## Consequences
- Every later AI feature uses this crate and the data rule, or changes this ADR.
