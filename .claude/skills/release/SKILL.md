---
name: release
description: Release Kansha - update the software it is built from, correct the guide, bump the version, run the complete test suite, commit, close finished issues, push, build on GitHub, and put the .deb in ~/Downloads
argument-hint: "[version, e.g. 0.109.0; left out: worked out from the changes]"
disable-model-invocation: true
---

# Release Kansha

Version asked for (may be empty): $ARGUMENTS

Typing `/release` is the go-ahead for everything below: the complete test
suite, commits, pushes to `main`, closing finished issues, and pushing the
version tag. It overrides "Do not commit or push" in `CLAUDE.md` for this
release only. Don't ask again for those. The GitHub release stays a draft;
never publish it.

Stop and ask only where a step says so. If you stop, say what is already done
and what isn't. Run a step's independent commands at the same time, and
anything that takes minutes in the background.

## 1. See where things stand

- `git fetch --tags`, then: on `main`, and not behind `origin/main`. If it's
  behind or has diverged, stop and ask.
- The last release is the newest `v*` tag by version
  (`git tag --list 'v*' --sort=-v:refname`).
- Read every commit since that tag, and any uncommitted changes. Uncommitted
  work goes into the release if it's plainly finished; if it looks half done
  or you can't tell what it's for, stop and ask.
- Nothing changed since the last release: say so and stop.

## 2. Software up to date

- `just outdated`. Take every update marked "in range" (`npm update`,
  `cargo update`), so that step 5 tests it. `@tauri-apps/api` and the `tauri`
  crate must have the same major and minor version.
- The pins on `webview2-com`, `windows-core`, `webkit2gtk` and `gtk` follow the
  versions Tauri's `wry` uses. After an update each must be in `Cargo.lock`
  once; if one is there twice, move its pin. Linux tests don't show this: the
  Windows build fails.
- Something marked "held" is a pin or a new major version: don't change it
  unasked. List what is held and ask once whether to update it now or release
  without it. Don't ask again about one Stan has already decided to hold.
- Updates that need more than small code changes: stop and ask.
- `cargo audit` and `npm audit --omit=dev`. An advisory with no fix to take
  goes in the report.

## 3. Guide, spec and pictures

The tests don't check whether the guide's wording is true, so read:

- For each change since the last release that a user could notice, search every
  chapter in `guide/chapters/` for statements about it. Compare them with the
  code, and correct what's wrong or missing. Kansha has no in-app tutorials
  yet (#62); once it has, they get the same check.
- If a view in a guide picture looks different now, retake that one:
  `just ui-guide-shots <id>`, and look at the new picture. Commit only
  pictures a chapter uses.
- Each behavior change has its requirement in `devdocs/kansha-spec.md`, a
  bumped spec version, and an Appendix A entry.
- A migration that is in a released version is never edited
  (`git diff <last tag> -- crates/kansha-core/src/persistence/migrations`
  shows only new files).

## 4. Version

- Use the version asked for. If none was, work it out from all the changes
  since the last release: y for any new feature or behavior, however small
  (z goes back to 0); z when there are only fixes and guide updates. x is
  Stan's decision: if the changes seem to call for it, stop and ask.
- It must be newer than the last tag, and have no tag or GitHub release yet.
- `just version <version>`.

## 5. Complete test suite

- `just test-all`, in the background. Logs are in `target/test-all/`. Nothing
  else heavy at the same time: it times queries.
- On a failure, find the cause and fix it: the app if the app is wrong, the
  test only if the test is wrong or a deliberate change made it out of date.
  An engine bug fix adds a test that fails first. Never loosen, skip or delete
  a test, or accept a snapshot, to make a failure go away. Stop and ask if the
  fix needs a decision about how the app should behave.
- While fixing, rerun only what failed. Then run `just test-all` again from
  the start: the release needs one complete clean run on the final code.
- A check that fails once and then passes is a problem to look into, not a
  pass. Repeat it several times, and fix the cause or report it.

## 6. Commit

- Commit in sensible pieces, following "Workflow" in `CLAUDE.md`: summary of
  72 characters or less, body wrapped at 72 with requirement IDs, and any
  API change or Schema change. Software updates get their own commit. The
  last commit's summary ends with the version, or is `Set <version>`.
- Stage files by name, and check that nothing private is in them: the repo is
  public. No account numbers, real amounts, names or home folder paths.
- `Closes #N` only for issues that step 7 would close; `Refs #N` for others.

## 7. Push and close finished issues

- `git push origin main`.
- Look at each open issue named in the commits since the last release. Close
  it only if everything under "Done when" is met: comment with the commit,
  close it if the push didn't, and set it to Done on the project board (owner
  `sparsileg`, project 16).
- Leave open anything partly done, or waiting for Stan to do or check
  something, and list it in the report.

## 8. Build on GitHub

- Check that `HEAD` is the pushed, tested commit, then
  `git tag v<version>` and `git push origin v<version>`.
- Find the `Release` run for that tag and the `CI` run for `main`, and wait
  for both in the background (`gh run watch <id> --exit-status`). Release
  has taken 25 to 30 minutes, CI about 9. CI is the only test on Windows.
- If a job fails, read its log. For a passing fault (network, runner):
  `gh run rerun <id> --failed`. If the code or workflow needs a fix, make it,
  test it and push it, then stop and ask before moving the tag or deleting
  the draft release.

## 9. The .deb

- `just deb <version>`. It checks the version inside the file. Don't install
  it, and leave older .debs alone.

## 10. Report

Play 10 beeps:
`for i in $(seq 10); do paplay /usr/share/sounds/freedesktop/stereo/bell.oga; done`

Then say, briefly: the version and why that number; what's in it; software
updated and software held; what was corrected in the guide; the test results,
with anything that failed and how it was fixed; API or Schema changes; issues
closed and left open; the build's result and that the release is a draft until
Stan publishes it; where the .deb is and the command to install it; whether
the spec needs syncing to the Claude Project copy; and anything skipped or
that needs Stan.
