# Hyperbox tasks

The [private Hyperbox project](https://github.com/users/daedlock/projects/4) holds planned backlog tasks (`HB-NNN`). Do not create project items for ad-hoc tasks or bug fixes requested in chat — the PR holds the goal, diff, checks and status. Ask the owner questions directly in chat, not in a board item. Drafts stay in the project if the code repository becomes public. Keep private planning text out of repository issues, PR descriptions and tracked files.

## Find and update planned work

Use a GitHub account with project access. The GitHub CLI needs the `project` scope to write. If access fails, report the error to the owner before taking a task.

```sh
# Show the queue with one row per task.
gh project item-list 4 --owner daedlock --query 'status:Todo' --limit 1000 --format json --jq '.items[] | select(.title | startswith("HB-")) | [.title, .status] | @tsv'

# Read a task, including its goal, dependencies, acceptance checks and notes.
gh project item-list 4 --owner daedlock --query 'HB-165' --format json --jq '.items[] | select(.title | startswith("HB-165 "))'

# Get the Status field ID and option IDs used by item-edit.
gh project field-list 4 --owner daedlock --format json --jq '.fields[] | select(.name == "Status")'
```

- When the owner asks to add a planned backlog item, take the next unused HB ID across the project and archive (the highest `HB-` title plus one). Create a draft with `gh project item-create 4 --owner daedlock --title "HB-NNN Title" --body "$(cat task.md)"`. Write the goal, scope, dependency names, relevant plan requirements and “Done when” checks in the description. Link each dependency and related HB task to its private project item. Link decisions, specs and designs where you cite them. Use a GitHub permalink for source files and identify commands and local outputs explicitly. Set Status to Todo.
- Before starting an `HB-NNN` item, check each dependency in the project. For work completed before the migration, open its linked archive record. The default branch also holds the historical HB files. Set In Progress when all dependencies are Done. Set Blocked and record the cause if work cannot proceed.
- To set Status, use `gh project item-edit --project-id PVT_kwHOAAzaas4BsFYv --id ITEM_ID --field-id STATUS_FIELD_ID --single-select-option-id OPTION_ID`. Use the top-level item ID. To edit the draft body, use the project UI or fetch the latest body and use `gh project item-edit --id DRAFT_CONTENT_ID --body "$(cat task.md)"` with the complete updated text. Preserve the other contributors’ notes.
- For a task that came from the board, record evidence and set Review when the PR is open; set Done after the merge. Record design and product acceptance in the same item.

## Architecture decisions

When a task cites an architecture decision, link its entry in the private [decision index](https://github.com/users/daedlock/projects/4?pane=issue&itemId=308859861). Project readers can read the full text there. When a decision changes, the session that changes it updates the project copy and its source revision. Label proposed decisions as drafts.

## Repository records

Planned tasks live in the private project. The old HB Markdown files, the generated board and the questions file were removed on 2026-11-20; read them at commit `bd3f40d2` (`git show bd3f40d2:tasks/HB-…`) or through the pinned links in the project items. `plans/` holds the program plans. Time logging (`timelog.csv`, `timelog.py`, `checklog.py`, `check.sh`) is retired: do not add new rows or `## Time` sections.
