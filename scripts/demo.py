#!/usr/bin/env python3
"""Creates the fictional projects used for screenshots and for trying the app.

Usage: demo.py <directory>

Writes three bd projects under <directory>/projects and an activity log under
<directory>/support. Every name and task is invented.
"""

import json
import os
import subprocess
import sys
from datetime import datetime, timedelta, timezone
from pathlib import Path

NOW = datetime.now(timezone.utc).replace(microsecond=0)
PEOPLE = ["Maya Chen", "Jonas Weber", "Priya Nair", "Leo Martins"]


def stamp(hours_ago):
    return (NOW - timedelta(hours=hours_ago)).strftime("%Y-%m-%dT%H:%M:%SZ")


# (key, title, type, priority, status, sprint, who, age in days, extra)
HARBOR = [
    ("a1", "Project skeleton and CI pipeline", "chore", 1, "closed", 1, 0, 30, {}),
    ("a2", "Sign in with Apple", "feature", 1, "closed", 1, 2, 29, {}),
    ("a3", "Design tokens for light and dark", "task", 2, "closed", 1, 1, 29, {}),
    ("a4", "Roast catalogue screen", "feature", 2, "closed", 2, 0, 22, {}),
    ("a5", "Image caching for product photos", "task", 2, "closed", 2, 3, 21, {}),
    ("a6", "Crash when the cart is emptied twice", "bug", 0, "closed", 2, 2, 20, {}),
    ("a7", "Subscription plan picker", "feature", 1, "closed", 3, 0, 14, {}),
    ("a8", "Offline cache for the catalogue", "task", 1, "closed", 3, 1, 13, {}),
    ("b1", "Offline sync for subscription changes", "feature", 1, "in_progress", 4, 0, 6,
     {"labels": ["sync"], "estimate": 480, "assignee": 0}),
    ("b2", "Push notification when a box ships", "feature", 1, "in_progress", 4, 2, 5,
     {"labels": ["push"], "estimate": 240}),
    ("b3", "Conflict screen for edits made offline", "task", 1, "open", 4, 0, 5,
     {"blocked_by": ["b1"], "labels": ["sync"]}),
    ("b4", "Retry queue with exponential backoff", "task", 2, "open", 4, 1, 5,
     {"blocked_by": ["b3"], "labels": ["sync"]}),
    ("b5", "Pause a subscription for up to 3 months", "feature", 2, "open", 4, 3, 4, {}),
    ("b6", "Price shows two currency symbols", "bug", 0, "open", 4, 1, 1, {}),
    ("b7", "VoiceOver labels on the plan picker", "task", 2, "closed", 4, 3, 6, {}),
    ("b8", "Haptic feedback on checkout", "chore", 3, "closed", 4, 2, 6, {}),
    ("c1", "Gift a subscription", "feature", 2, "open", 5, None, 3, {}),
    ("c2", "Gift card redemption screen", "task", 2, "open", 5, None, 3, {"blocked_by": ["c1"]}),
    ("c3", "Home screen widget: next delivery", "feature", 3, "open", 5, None, 3, {}),
    ("c4", "Decide on the analytics provider", "decision", 2, "open", 5, 0, 2, {}),
    ("c5", "Launch checklist for the App Store", "epic", 1, "open", 5, 1, 2, {}),
    ("c6", "Tablet layout for the catalogue", "feature", 4, "deferred", None, None, 10, {}),
    ("c7", "Dark mode for marketing emails", "chore", 4, "deferred", None, None, 9, {}),
    ("c8", "Payment provider webhooks in staging", "task", 1, "blocked", 4, 1, 4, {}),
]

API = [
    ("a1", "Order service schema", "task", 1, "closed", 1, 1, 24, {}),
    ("a2", "Token refresh endpoint", "feature", 1, "closed", 1, 3, 1, {}),
    ("b1", "Rate limit the public catalogue", "task", 2, "in_progress", 2, 1, 0.15, {}),
    ("b2", "Idempotency keys for payments", "feature", 1, "open", 2, 3, 3, {}),
    ("b3", "Nightly export of shipped orders", "chore", 3, "open", 2, None, 3, {}),
]

WEB = [
    ("a1", "Landing page rewrite", "task", 2, "closed", 1, 2, 1, {}),
    ("a2", "Checkout form validation", "bug", 1, "open", 2, 2, 2, {}),
    ("a3", "Pricing page experiment", "feature", 3, "open", 2, None, 2, {}),
]

DESCRIPTIONS = {
    "b1": "Changes made without a connection are stored locally and replayed in order "
    "once the phone is back online.\n\nThe server wins on price, the phone wins on "
    "delivery address.",
}
ACCEPTANCE = {
    "b1": "- Pause, resume and address changes work in airplane mode\n"
    "- Nothing is lost when the app is closed before reconnecting\n"
    "- A conflict is shown, never silently dropped",
}
COMMENTS = {
    "b1": [
        (1, 50, "Queue and replay are in. Address conflicts still need the screen from the next task."),
        (0, 20, "Tested on a flaky network: 40 changes replayed in order."),
        (2, 3, "Let's ship it behind a flag first."),
    ],
}


def issue(prefix, row):
    key, title, kind, priority, status, sprint, who, age, extra = row
    ident = f"{prefix}-{key}"
    created = age * 24
    record = {
        "id": ident,
        "title": title,
        "issue_type": kind,
        "priority": priority,
        "status": status,
        "created_at": stamp(created),
        "created_by": PEOPLE[0],
        "owner": "",
        "labels": ([f"sprint-s{sprint:02d}"] if sprint else []) + extra.get("labels", []),
        "description": DESCRIPTIONS.get(key, "") if prefix == "hb" else "",
        "acceptance_criteria": ACCEPTANCE.get(key, "") if prefix == "hb" else "",
        "dependencies": [
            {"issue_id": ident, "depends_on_id": f"{prefix}-{other}", "type": "blocks",
             "created_at": stamp(created), "created_by": PEOPLE[0]}
            for other in extra.get("blocked_by", [])
        ],
    }
    if who is not None:
        record["assignee"] = PEOPLE[who]
    if "estimate" in extra:
        record["estimated_minutes"] = extra["estimate"]
    if status == "in_progress":
        record["started_at"] = stamp(min(created - 2, 52 if key == "b1" else 7))
    if status == "closed":
        taken = 3 + (len(title) % 9) * 4
        record["started_at"] = stamp(created - 3)
        record["closed_at"] = stamp(max(created - 3 - taken, 1))
        record["close_reason"] = "Done and reviewed"
    if status == "deferred":
        record["defer_until"] = stamp(-24 * 40)
    # The activity window sorts by this, so it has to differ from task to task.
    record["updated_at"] = record.get("closed_at") or record.get("started_at") or record["created_at"]
    if prefix == "hb" and key in COMMENTS:
        record["comments"] = [
            {"issue_id": ident, "author": PEOPLE[author], "text": text, "created_at": stamp(hours)}
            for author, hours, text in COMMENTS[key]
        ]
    return record


def create(root, home, name, prefix, rows):
    project = root / name
    project.mkdir(parents=True)
    # A throwaway HOME keeps the real git identity out of the demo data.
    env = dict(os.environ, HOME=str(home), BEADS_ACTOR=PEOPLE[0], GIT_CONFIG_NOSYSTEM="1")

    def run(*command):
        subprocess.run(command, cwd=project, env=env, check=True, stdout=subprocess.DEVNULL)

    run("git", "init", "-q")
    run("git", "config", "user.name", PEOPLE[0])
    run("git", "config", "user.email", "maya@example.com")
    run("bd", "init", "--prefix", prefix, "--non-interactive", "--skip-agents", "--skip-hooks")
    data = project / "demo.jsonl"
    data.write_text("".join(json.dumps(issue(prefix, row)) + "\n" for row in rows))
    run("bd", "import", str(data), "--sandbox")
    data.unlink()


def activity(support):
    entries = [
        (0.4, "hb-b6", "Price shows two currency symbols", "Priority P1 → P0"),
        (1.5, "hb-b1", "Offline sync for subscription changes", "Comment: Let's ship it behind a flag first."),
        (5, "hb-b5", "Pause a subscription for up to 3 months", "Sprint s05 → s04"),
        (26, "hb-c4", "Decide on the analytics provider", "Assignee none → Maya Chen"),
        (30, "hb-b2", "Push notification when a box ships", "Status open → in progress"),
    ]
    support.mkdir(parents=True)
    with (support / "activity.jsonl").open("w") as log:
        for hours, ident, title, what in sorted(entries, reverse=True):
            entry = {"at": int((NOW - timedelta(hours=hours)).timestamp()), "project": "harbor-app",
                     "id": ident, "title": title, "what": what, "manual": True}
            log.write(json.dumps(entry) + "\n")


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    base = Path(sys.argv[1]).resolve()
    if base.exists():
        sys.exit(f"{base} already exists")
    home = base / "home"
    home.mkdir(parents=True)
    for name, prefix, rows in [("harbor-app", "hb", HARBOR), ("harbor-api", "api", API),
                               ("harbor-web", "web", WEB)]:
        create(base / "projects", home, name, prefix, rows)
    activity(base / "support")
    print(base / "projects")


if __name__ == "__main__":
    main()
