---
name: release
description: Release Kansha - start a Claude cloud session that updates the software, corrects the guide, bumps the version, runs the complete test suite, pushes and has GitHub build the installers as a draft, so the computer can be off; "finish" does the last checks on this computer
argument-hint: "[version, e.g. 0.109.0; left out: worked out from the changes] | finish"
disable-model-invocation: true
---

# Release Kansha

Asked for (may be empty): $ARGUMENTS

Two local parts, with the work between them done in a Claude cloud session
that follows `cloud.md`. Typing `/release` is the go-ahead for all of it,
including the commits, pushes to `main` and closing of finished issues in
`cloud.md`. The GitHub release stays a draft; never publish it.

## Start (computer on, a few minutes)

1. `git fetch --tags`. On `main`, and level with `origin/main`. Uncommitted
   work isn't seen by the cloud: commit and push it if it's plainly finished
   (rules in `cloud.md`, step 6, without `[release]`); if it looks half done or
   you can't tell what it's for, stop and ask. If `main` has diverged, stop and
   ask. Nothing changed since the last `v*` tag: say so and stop.
2. `just outdated`. If something "held" is new since Stan last decided, ask
   once whether to update it now. Put his decisions in the prompt below.
3. Start one cloud session on `github.com/sparsileg/kansha`, on the Claude
   environment with full network access (`RemoteTrigger`: create a one-time
   scheduled task a few minutes ahead, or `run` it). The prompt: follow
   `.claude/skills/release/cloud.md`; the version asked for; the software
   Stan holds; that Stan typed `/release`.
4. Watch it until it has the repo, `scripts/cloud-setup.sh` is running, and it
   can push (`git push --dry-run origin main`). Then say: "You can turn off
   your computer now", with the session's link.

## Finish (`/release finish`, computer on again)

1. Read the cloud session's report, and check it against GitHub: the draft, its
   files, the tag, and the `CI` run for the tagged commit.
2. `just perf` on the tagged commit, with nothing heavy beside it. A failure
   means the release isn't published: say so first.
3. Set the issues it closed to Done on the project board (owner `sparsileg`,
   project 16).
4. `just deb <version>`. It checks the version inside the file. Don't install
   it, and leave older .debs alone.
5. Play 10 beeps:
   `for i in $(seq 10); do paplay /usr/share/sounds/freedesktop/stereo/bell.oga; done`
6. Report briefly: whether it's ready to publish, the report's main points,
   software updates left for Stan to decide, the `just perf` result, issues
   closed and left open, and where the .deb is with the command to install it.
