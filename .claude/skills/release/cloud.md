# Release Kansha: the cloud part

For the Claude cloud session that `/release` (`SKILL.md`) starts. Stan's
computer is off and nobody is watching. His `/release` is the go-ahead for
everything below: software updates in range, fixes, commits, pushes to `main`,
closing finished issues, and the push that starts the release build. It
overrides "Do not commit or push" in `CLAUDE.md` for this release only. The
GitHub release stays a draft; never publish it.

Work alone to the end. Where a step says stop, push nothing marked
`[release]`, and end with the report: what is done, what isn't, and the
question for Stan. He can answer in this session. Never skip a check to avoid
stopping. Anything a check could not do here goes in the report.

This machine:

- A command runs at most 10 minutes in the foreground: run long ones in the
  background and wait for them. Run a step's independent commands at the same
  time.
- Tags can't be pushed from here; GitHub makes the tag. `gh pr` and `gh issue`
  may be refused: use `gh api repos/sparsileg/kansha/...`.
- `export CARGO_INCREMENTAL=0` for all builds: the disk is small. If it still
  fills up, delete what this session built in `target/`.
- Treat the repo as public, even while it is private. No account numbers, real
  amounts, names, email addresses or home folder paths in anything committed or
  posted.

## 0. Set up

Run `scripts/cloud-setup.sh` in the background, and put `~/.cargo/bin` on the
`PATH`. If something it installs is missing or refused, fix the script, and
commit the fix with the release. The UI checks need a display: run
`xvfb-run -a dbus-run-session -- just test-all`.

## 1. See where things stand

- `git fetch --tags`, then: on `main`, and not behind `origin/main`. If
  it's behind or has diverged, stop.
- The last release is the newest `v*` tag by version
  (`git tag --list 'v*' --sort=-v:refname`).
- Read every commit since that tag.
- Nothing changed since the last release: say so and stop.

## 2. Software up to date

- `just outdated`. Take every update marked "in range" (`npm update`,
  `cargo update`), so that step 5 tests it. `@tauri-apps/api` and the `tauri`
  crate must have the same major and minor version.
- The pins on `webview2-com`, `windows-core`, `webkit2gtk` and `gtk` follow the
  versions Tauri's `wry` uses. After an update each must be in `Cargo.lock`
  once; if one is there twice, move its pin. Linux tests don't show this: the
  Windows build fails.
- Something marked "held" is a pin or a new major version: leave it
  as it is. List it in the report, with the ones Stan has already decided to
  hold apart: he decides before publishing whether a new one stops the release.
- Updates that need more than small code changes: leave them out and list them
  the same way.
- `cargo audit` and `npm audit --omit=dev`. An advisory with no fix to take
  goes in the report.

## 3. Guide, spec and pictures

The tests don't check whether the guide's wording is true, so read:

- For each change since the last release that a user could notice, search every
  chapter in `guide/chapters/` for statements about it. Compare them with the
  code, and correct what's wrong or missing. The in-app tour
  (`src/lib/tour/steps.ts`) gets the same check.
- If a view in a guide picture looks different now, retake that one:
  `just ui-guide-shots <id>`, and look at the new picture. Commit only
  pictures a chapter uses. If the text looks different from the other pictures
  (this machine's fonts), don't commit it: list it in the report.
- Each behavior change has its requirement in `devdocs/kansha-spec.md`, a
  bumped spec version, and an Appendix A entry.
- A migration that is in a released version is never edited
  (`git diff <last tag> -- crates/kansha-core/src/persistence/migrations`
  shows only new files).

## 4. Version

- Use the version asked for. If none was, work it out from all the changes
  since the last release: y for any new feature or behavior, however small
  (z goes back to 0); z when there are only fixes and guide updates. x is
  Stan's decision: if the changes seem to call for it, stop.
- It must be newer than the last tag, and have no tag or GitHub release yet.
- `just version <version>`.

## 5. Complete test suite

- `just test-all`, in the background. Logs are in `target/test-all/`. Nothing
  else heavy at the same time: it times queries.
- On a failure, find the cause and fix it: the app if the app is wrong, the
  test only if the test is wrong or a deliberate change made it out of date.
  An engine bug fix adds a test that fails first. Never loosen, skip or delete
  a test, or accept a snapshot, to make a failure go away. Stop if the fix
  needs a decision about how the app should behave.
- `just perf` has limits set for Stan's computer. If it is the only failure,
  compare with the last release: check out its tag in a git worktree and run
  `just perf` there too. Slow there as well: this machine is slow, so go on,
  and put both results in the report. Slower than the last release: a real
  failure; fix it.
- While fixing, rerun only what failed. Then run `just test-all` again from
  the start: the release needs one complete clean run on the final code
  (only the `just perf` case above excepted).
- A check that fails once and then passes is a problem to look into, not a
  pass. Repeat it several times, and fix the cause or report it.

## 6. Commit

- Commit in sensible pieces, following "Workflow" in `CLAUDE.md`: summary of
  72 characters or less, body wrapped at 72 with requirement IDs, and any
  API change or Schema change. Software updates get their own commit. The
  last commit's summary ends with the version, or is `Set <version>`, and its
  body has the line `[release]`: that starts the build. No other commit has
  that text.
- Stage files by name, and check that nothing private is in them: treat the
  repo as public. No account numbers, real amounts, names or home folder paths.
- `Closes #N` only for issues that step 8 would close; `Refs #N` for others.

## 7. Push, build on GitHub

- Check that the working tree is clean and `HEAD` is the tested commit, then
  `git push origin main`.
- Find the `Release` and `CI` runs for that commit, and wait for both in the
  background (`gh run watch <id> --exit-status`, or `gh api`). Release has
  taken 12 to 30 minutes, CI about 9. CI is the only test on Windows.
- Release makes the draft, builds the guide and both installers, and tags the
  commit last. Check that the draft has `Kansha_amd64.deb`,
  `Kansha_x64-setup.exe` and `kansha-guide.pdf`, and that the tag is there.
- If a job fails, read its log. For a passing fault (network, runner):
  `gh run rerun <id> --failed`. If the code or workflow needs a fix and the tag
  isn't there yet: fix it, run the complete suite again if the app's code
  changed (only the tests concerned if not), and push it in a commit with
  `[release]`; the new run replaces the draft. If the tag is there (a CI
  failure found late), push the fix without `[release]`, and stop: Stan
  decides whether to publish. Never move or delete a tag.

## 8. Close finished issues

- Look at each open issue named in the commits since the last release. Close
  it only if everything under "Done when" is met, with a comment naming the
  commit. Leave open anything partly done, or waiting for Stan to do or check
  something.
- Don't try the project board: the local part does that.

## 9. Report

End with a final message, brief and in plain words. First line: whether the
draft is ready, or why not. Then: the version and why that number; what's in
it; software updated and software held; what was corrected in the guide; the
test results, with anything that failed and how it was fixed; the `just perf`
result; API or Schema changes; issues closed and left open; the build's result;
whether the spec needs syncing to the Claude Project copy; anything skipped or
that needs Stan. Last: the draft shouldn't be published until `/release finish`
has passed on his computer.
