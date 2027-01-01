# Kansha — Release Checklist

`/release` in Claude Code does the routine part: software updates,
guide, version, the complete suite (`just test-all`), commits, issues,
push, tag, GitHub build, and the `.deb`. Most of it runs in a Claude
cloud session, with the computer off; `/release finish` does the rest. It leaves out coverage and
the MSRV check (§3), and what needs Stan: §4, §6, §8, and Publish.

Work through this list before a build is installed over the
production book or tagged as a version (spec §21). Copy it into the
release notes and tick each step. A step that is skipped says why.

Release: X.Y.Z · last release: A.B.C · date: ______

The last release is the latest version tag (`git describe --tags
--abbrev=0`); BASE below defaults to it.

Commands run from the repository folder. `release-check` and
`version` are bash scripts on Kubuntu and PowerShell scripts
(`scripts/*.ps1`, Windows PowerShell 5.1 or later) on Windows; `just`
picks the right one.

## 1. Scope

1. [ ] Every requirement meant for this release is built. The rest
   are listed as not built in spec §23.
2. [ ] The spec version is bumped, and Appendix A has an entry for
   each change.
3. [ ] Phase notes are written for any phase that ended.
4. [ ] Open decisions this release depends on are decided (spec
   Part V).

## 2. Version number

1. [ ] Set the new version everywhere it is written:

   ```sh
   just version X.Y.Z
   ```

   This sets `Cargo.toml`, `package.json`, `package-lock.json`,
   `src-tauri/tauri.conf.json`, `src/lib/version.test.ts`, and
   `Cargo.lock`, then lists the changed files.

## 3. Automated checks

1. [ ] Run every automated check:

   ```sh
   just release-check BASE
   ```

   BASE is the last release's tag or commit. Leave it out to use the
   latest tag. It takes several minutes, since it
   runs the tests three times (plain, coverage, and the release
   build for timings).

2. [ ] Every line of the summary at the end is PASS or NOTE. The
   summary is also saved in `target/release-check/summary.txt`, with
   each check's full output beside it.

   | Check | PASS means | On FAIL |
   |---|---|---|
   | just check | Format, clippy, svelte-check, and every Rust and frontend test pass | Fix, rerun |
   | version | All the places in §2 agree | `just version X.Y.Z` |
   | bindings | `bindings.ts` matches the Rust command signatures | Review the diff `just bindings` made; commit it |
   | snapshots | No pending report snapshots (TEST-090) | `just snap-review` |
   | migrations | No released migration was edited | Undo the edit; add a new migration instead |
   | trace | Every uncited requirement is one §23 lists as not built (TEST-070) | Add a test, or list it in §23 |
   | MSRV | The workspace builds with Rust 1.100 | Replace the newer language feature |
   | perf | The large-book timings are within limits (NFR-040, NFR-050) | Known issue in the release notes, or fix |
   | vulnerabilities | No library in the app has a published vulnerability (`cargo audit`, `npm audit --omit=dev`) | Update that library, rerun; it blocks the release |

3. [ ] Act on each NOTE:

   - **coverage**: record the line coverage in the release notes
     beside the last release's (TEST-150). If a money, lot, or report
     file dropped, look at its unrun lines in
     `target/llvm-cov/html/index.html`.
   - **timings**: record them in the release notes.
   - **snapshots changed**: each changed report layout was meant; name
     it in the release notes.
   - **new migrations**: a ⚠ Schema change. Each has a migration test
     (TEST-100), and §4 below matters more than usual.
   - **MSRV not checked**: install the toolchain once, then rerun:

     ```sh
     rustup toolchain install 1.100.0
     ```

   - **cargo audit warnings**: libraries no longer maintained or
     withdrawn, not vulnerabilities. Look for a new one.
   - **uncommitted changes**: expected before the release commit.

4. [ ] `cargo audit` is installed, for the vulnerabilities check:

   ```sh
   cargo install cargo-audit --locked   # once
   ```

5. [ ] Pinned dependencies (specta, age, zip, …) are unchanged, or the
   change was agreed:

   ```sh
   git diff BASE -- Cargo.toml crates/*/Cargo.toml src-tauri/Cargo.toml package.json
   ```

6. [ ] Windows release only: on Windows, run the checks by hand
   (NFR-010):

   ```powershell
   just check
   just report
   ```

7. [ ] While CI is enabled (TEST-140): the latest run is green on
   Ubuntu and Windows.

To run only trace and coverage while working:

```sh
just report
```

## 4. Data safety

The app migrates the book when it opens it, and an older build then
refuses that book (spec §21). There is no way back except a backup.

1. [ ] In the current build, make a backup and verify it:

   1. File > Back Up Now.
   2. Settings > Verify backup…, and pick that backup.
   3. In Settings, check the backup folder is where you expect.

2. [ ] In the current build, export the figures to compare with,
   as CSV:

   1. Net Worth for today.
   2. Tax Schedule for last year.

3. [ ] Trial the new build on a copy of the book:

   1. Copy the book and its key file to a scratch folder.
   2. Run the new build on the copy (from the repository, or the
      installed binary with the same variable):

      ```sh
      KANSHA_DB=/path/to/copy/kansha.db just dev
      ```

   3. The copy opens and File > Integrity Check is clean.
   4. Net Worth and the Tax Schedule match the CSVs, except where
      this release meant them to change.

4. [ ] Keep the last release's installer until the new one has run
   on the book for a while.

## 5. Build

1. [ ] Rebuild the User's Guide, so it shows X.Y.Z (needs pandoc
   and typst, so on Kubuntu). It is not committed:

   ```sh
   just guide
   ```

2. [ ] Build the installers:

   ```sh
   just build
   ```

   They are in `target/release/bundle/`: the `.deb` on Kubuntu, the
   NSIS installer on Windows. These builds are for trying the
   release on the book; the published installers come from GitHub
   (§7).

3. [ ] Install it. Help > About Kansha shows X.Y.Z; Help > User's
   Guide opens the guide.

## 6. Smoke test on the book

1. [ ] Sign in with the backup passphrase; the book opens.
2. [ ] File > Integrity Check is clean.
3. [ ] Account balances and Net Worth match the CSVs from §4.
4. [ ] In a bank register and an investment register, enter a
   transaction, then undo it.
5. [ ] Run a saved report. Save it as a PDF and print it from the
   viewer.
6. [ ] File > Back Up Now works, and Settings > Verify backup… passes
   on that backup.
7. [ ] Each change in this release's Appendix A entries works as
   described.
8. [ ] Font size 24 in a window 1280 px wide: the register's Payee,
   Category and Memo can be read, and it scrolls sideways to the
   Balance and to the entry row's buttons (NFR-080).

## 7. Record

1. [ ] Release notes: what changed, any ⚠ Schema change or ⚠ API
   change, known issues, coverage, and timings.
2. [ ] Run `/ship` in Claude Code. It checks the versions, that
   tag vX.Y.Z is new, and runs `just perf` and `just check`; then it
   commits, tags vX.Y.Z, and pushes main and the tag (you approve the
   push). The tag starts `.github/workflows/release.yml` on GitHub,
   which builds the `.deb` (Ubuntu 22.04) and the NSIS installer
   (Windows) into a draft release vX.Y.Z. A tag that does not match
   the version files fails before building.
3. [ ] For 1.0, and after any packaging change, run §8 on the
   draft release's installers first.
4. [ ] Paste the release notes into the draft, then Publish (in the
   `/ship` pane, or on GitHub).
5. [ ] Sync the spec to the Claude Project copy.

## 8. First install (1.0 and after a packaging change)

A stranger's path, not ours: no data folder, no book, no settings,
the installers GitHub built, and a Quicken file to bring in (#95).
Run it on the draft release's assets before Publish, once on each
system. Anything found is fixed, or listed under Known issues in the
release notes (Windows-only ones say so).

Machines, never the production book:

- **Windows:** the spare removable NVMe kept for testing, so
  WebView2 is seen as users see it.
- **Linux:** a clean KVM virtual machine (Kubuntu or Ubuntu 24.04),
  rolled back to its after-setup snapshot before each run.

Test file: the anonymized Quicken export (#106), kept outside the
repository; never the real one, never `tests/fixtures/qif/whole.qif`
(too small for this). Make it with
`just qif-anonymize REAL.QIF ~/somewhere/fuzzed.qif`; each run makes
a different file. Look at it, and at what the script reports, before
using it.

1. [ ] **Install** from the draft release: `Kansha_amd64.deb`
   (`sudo apt install ./Kansha_amd64.deb`) or
   `Kansha_x64-setup.exe`. Windows: write down SmartScreen's wording
   and check the guide's Getting Started still matches it. Help >
   About Kansha shows X.Y.Z.
   Installers are unsigned by choice (2026-12-28); decide again at
   1.0.
2. [ ] **First run:** the Set up screen opens. Create a new book,
   Empty, in the suggested data folder; backups to the default
   folder; choose a passphrase. The book opens. Quit, start again:
   it asks only for the passphrase and opens the same book. File >
   New… with "No passphrase": the book opens, and opens again at the
   next start without asking.
3. [ ] **Quicken import:** File > Import > QIF… with the test file.
   Test import, then Import. Accounts, categories, payees, and the
   investment accounts come in; each account's total matches the
   file; File > Integrity Check is clean.
4. [ ] **Daily use:** in a bank register, enter a transaction, then
   Edit > Undo it. In an investment register, enter a Buy. Reconcile
   one account to a statement balance.
5. [ ] **Reports:** run one, Save PDF, and print it from the viewer.
6. [ ] **Help:** F1 on a register and F1 in a dialog show the help
   popup; Help > User's Guide opens the guide; Help > User's Guide
   (PDF) opens the PDF.
7. [ ] **Backup:** File > Back Up Now; Settings > Verify backup…
   passes. Quit; restore that backup into a new book from the Set up
   screen (or File > Restore); it opens with the same balances.
8. [ ] **Upgrade:** install the same installer again (or the next
   build) over it. The book opens with only the passphrase; no
   Set up screen.
9. [ ] **Uninstall:** Linux `sudo apt remove kansha`; Windows
   Settings > Apps, leaving **Delete the application data**
   unticked. The app goes; the book and its backups stay. Install
   again: it opens the same book.
