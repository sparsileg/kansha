# Command line and file entry: hand test (#20)

Spec §14.3, CLI-010 … CLI-080. Plan: `cli-entry-plan.md`. Written
2026-10-12 for the book `test` at `~/kansha-test/`.
Every command is complete: copy and paste as is. Tick each box; note
anything odd with its step number.

## 0. Setup

- Build: `npm run tauri dev` (also builds the CLI binary).

- Book `test`: `~/kansha-test/test.db`. Names used
  below come from its names copy: `"Joint Checking"`, `"Rewards
  Card"`, `Food:Groceries`, `Car:Truck:Gas`,
  `House:Goods`.

- The path and names are examples: put your test book there, with
  accounts and categories of these names, or change them below.

- Account names hold spaces, so they are quoted. Known open item.

- Start with the app closed and the inbox empty:
  
  ```
  ls ~/kansha-test/test-inbox/
  ```

## A. Command line (app closed)

- [ ] **1. Help.** Usage text, exit 0; then the usage error, exit 2.
  
  ```
  ~/github/kansha/target/debug/kansha help; echo "exit $?"
  ~/github/kansha/target/debug/kansha run; echo "exit $?"
  ```

- [ ] **2. No book.** "No book at /no/such.db.", exit 1.
  
  ```
  ~/github/kansha/target/debug/kansha add --book /no/such.db today x 1 y acct z; echo "exit $?"
  ```

- [ ] **3. No names copy.** Move the copy aside, add, put it back.
  Answer: accepted (unverified) plus "names not checked: there is no
  names copy yet". `House:Stuff` is not in the book: it is accepted
  here and flagged at review (step 14).
  
  ```
  mv ~/kansha-test/test-names.txt ~/kansha-test/test-names.txt.bak
  ~/github/kansha/target/debug/kansha add --book ~/kansha-test/test.db today Target 12.34 House:Stuff acct "Joint Checking"; echo "exit $?"
  mv ~/kansha-test/test-names.txt.bak ~/kansha-test/test-names.txt
  ls ~/kansha-test/test-inbox/
  ```

- [ ] **4. Names copy.** `kansha-names 1`, `book "test"`,
  `date-format MM/DD/YYYY`, open checking/savings/cash/credit card
  accounts, expense categories only, no payees, no income categories.
  
  ```
  less ~/kansha-test/test-names.txt
  ```

- [ ] **5. One-line add.** "accepted (unverified): 1 entry for
  test". Case ignored; `groceries` (unique last part) resolves.
  
  ```
  ~/github/kansha/target/debug/kansha add --book ~/kansha-test/test.db today Kroger 45.20 groceries acct "rewards card"; echo "exit $?"
  ```

- [ ] **6. Bad names.** One error per name with close matches,
  exit 1, nothing new in the inbox. `Gas` alone is ambiguous
  (two Car gases, Utilities:Gas).
  
  ```
  ~/github/kansha/target/debug/kansha add --book ~/kansha-test/test.db today Shell 30.00 Gas acct "Jiont Checking"; echo "exit $?"
  ls ~/kansha-test/test-inbox/
  ```

- [ ] **7. Dates.** All three accepted; the newest inbox files show
  `2026-10-11`, `2026-10-01`, `2026-10-02`.
  
  ```
  ~/github/kansha/target/debug/kansha add --book ~/kansha-test/test.db yesterday Shell 30.00 Car:Truck:Gas acct "Rewards Card"
  ~/github/kansha/target/debug/kansha add --book ~/kansha-test/test.db 2026-10-01 Shell 31.00 Car:Truck:Gas acct "Rewards Card"
  ~/github/kansha/target/debug/kansha add --book ~/kansha-test/test.db 10/02/2026 Shell 32.00 Car:Truck:Gas acct "Rewards Card"
  tail -n +1 ~/kansha-test/test-inbox/*.txt
  ```

- [ ] **8. Bad amount.** Each refused with a reason, exit 1.
  
  ```
  ~/github/kansha/target/debug/kansha add --book ~/kansha-test/test.db today Shell 0 Car:Truck:Gas acct "Joint Checking"; echo "exit $?"
  ~/github/kansha/target/debug/kansha add --book ~/kansha-test/test.db today Shell 1.234 Car:Truck:Gas acct "Joint Checking"; echo "exit $?"
  ~/github/kansha/target/debug/kansha add --book ~/kansha-test/test.db today Shell abc Car:Truck:Gas acct "Joint Checking"; echo "exit $?"
  ```

- [ ] **9. Interactive add.**
  
  ```
  ~/github/kansha/target/debug/kansha add --book ~/kansha-test/test.db
  ```
  
  - Date: Enter → today.
  - Payee `Costco`, amount `100`.
  - Account: type `Joi` → asked again with close matches; then
    `Joi` + Tab completes.
  - Category `split`; `Line 1 amount (100.00 left):` →
    `60 Food:Groceries`; next prompt shows 40.00 left.
  - Line 2: `House:Goods` alone → "Enter the amount first", asked
    again. Then `40` alone → `Line 2 category (40.00):` asks for the
    category; `House:Goods`.
  - Memo `interactive` → accepted.
  - Run again, Ctrl+C at Payee → nothing saved, exit 1.
  - No history file: `ls -a ~ | grep -i hist` same as before.

- [ ] **10. File.** Accepted, 2 entries.
  
  ```
  cat > ~/t.txt <<'EOF'
  kansha-entries 1
  from "My laptop"
  2026-10-12 Costco 182.40 split acct "Joint Checking" id 1b4e28ba-2fa1-4d2a-9c3e-0f6a8b7c5d21
    120.00 Food:Groceries
    62.40 House:Goods memo "paper goods"
  2026-10-12 Costco -24.99 House:Goods acct "Joint Checking" memo "return" id 2c5f39cb-3ab2-4e3b-8d4f-1a7b9c8d6e32
  EOF
  ~/github/kansha/target/debug/kansha run --book ~/kansha-test/test.db ~/t.txt; echo "exit $?"
  ```

- [ ] **11. Stdin + sender.** Accepted; same ids, so skipped at
  review (step 15).
  
  ```
  cat ~/t.txt | ~/github/kansha/target/debug/kansha run --book ~/kansha-test/test.db --from Pat -; echo "exit $?"
  ```

- [ ] **12. Bad file.** Lines 3 and 6 reported with their line
  numbers (split does not add up; no `acct`), exit 1, nothing new in
  the inbox.
  
  ```
  cat > ~/bad.txt <<'EOF'
  kansha-entries 1
  from "My laptop"
  2026-10-12 Costco 100.00 split acct "Joint Checking"
    50.00 Food:Groceries
    40.00 House:Goods
  2026-10-12 Kroger 10.00 Food:Groceries
  EOF
  ~/github/kansha/target/debug/kansha run --book ~/kansha-test/test.db ~/bad.txt; echo "exit $?"
  ls ~/kansha-test/test-inbox/
  ```

## B. In the app

- [ ] **13. Review opens by itself.** Open `test`: Review Entries
  opens. Each row: date, payee, amount, account, category or
  "Split (n)" with lines, memo, sender (`My laptop`, `command
  line`). Inbox now empty:
  
  ```
  ls ~/kansha-test/test-inbox/
  ```

- [ ] **14. Unresolved name.** Target 12.34 (step 3) shows
  ⚠ House:Stuff with text; Approve disabled. Edit → `House:Goods`
  → Approve enabled → Approve.

- [ ] **15. Duplicate.** The two Costco entries from steps 10/11
  show once each.

- [ ] **16. Approve plain.** Approve Kroger 45.20 → status bar note.
  Rewards Card balance owed up 45.20; Food:Groceries
  45.20. Approve Costco −24.99 → Joint Checking up 24.99,
  House:Goods down 24.99.

- [ ] **17. Approve and open (split).** Costco 182.40 → Approve and
  open → register opens with split lines showing. End the edit →
  list reopens (entries remain).

- [ ] **18. Undo.** Approve a Shell entry, then Ctrl+Z →
  transaction gone, entry back in the list. Approve it again → new
  transaction.

- [ ] **19. Reject + Later.** Reject a Shell entry (confirm) → gone,
  ledger unchanged. Later closes the list; File > Review Entries…
  (n) shows the count and reopens it.

- [ ] **20. While open.** With the app open, run the command below
  in a terminal and do **not** click the window → within a second the
  menu count and status bar note change; the list does **not** pop
  up.
  
  ```
  ~/github/kansha/target/debug/kansha add --book ~/kansha-test/test.db today Wendys 9.87 "Food:Dining Out" acct "Rewards Card"
  ```

- [ ] **21. Import Entries….** First make the files, then
  File > Import > Entries…: pick `~/t2.txt` → 1 entry in the list;
  pick `~/bad.txt` → line errors shown, nothing added. Pick
  `~/t.txt` → nothing new (ids seen; the rejected one too).
  
  ```
  cat > ~/t2.txt <<'EOF'
  kansha-entries 1
  2026-10-12 Lowes 55.00 House:Maintenance acct "Joint Checking"
  EOF
  ```

- **22. Export Names for Phones…** Withdrawn: the export was removed
  (0.7.192, #60).

- [ ] **23. History.** Right-click the approved Wendys row →
  History…: the top heading reads `<when> · create · ui`, then a
  Field / Before / After table of the new transaction. (Receive and
  reject audit rows on `pending_entry` have no screen; integration
  tests only.)

## After

- Remove test files: `rm ~/t.txt ~/t2.txt ~/bad.txt`
- Full run pending: `just perf`, then `just check`, then commit.
