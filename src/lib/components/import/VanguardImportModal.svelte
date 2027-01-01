<script lang="ts">
  // File > Import > Vanguard or Fidelity… (MIG-205, MIG-206): choose one or more
  // transaction downloads, see what each row becomes and which are
  // already in the registers, answer what the file cannot say (money
  // source, conversion target, gifts), test, then import as one batch.
  // Every figure and every match comes from Rust; this only shows them
  // and collects the answers.
  import AllImports from "./AllImports.svelte";
  import FileDrop from "./FileDrop.svelte";
  import { dropped } from "./dropped";
  import { confirmRollback, rollbackDone } from "./rollback";
  import { SECURITY_TYPES } from "../../invest/securityTypes";
  import Modal from "../Modal.svelte";
  import DatePicker from "../invest/DatePicker.svelte";
  import ScrollBox from "../ScrollBox.svelte";
  import { tick } from "svelte";
  import { call, commands } from "../../api";
  import { displayDate, displayDatesIn } from "../../format/date";
  import { formatMoney } from "../../format/money";
  import { formatPrice, formatQuantity } from "../../format/quantity";
  import { investState } from "../../state/invest.svelte";
  import { listsState } from "../../state/lists.svelte";
  import { everythingChanged } from "../../state/refresh";
  import type {
    ImportBatch,
    ImportNote,
    SecurityType,
    ShareOutChoice,
    Target,
    VanguardOptions,
    VgAccountPreview,
    VgHoldingCheck,
    VgPreview,
    VgResult,
    VgRow,
    VgSecurityPreview,
    VgStatus,
  } from "../../types/bindings";

  let { onclose }: { onclose: () => void } = $props();

  /** No answers given yet: what the first preview of the files is made with. */
  const fresh = (): VanguardOptions => ({
    accounts: {},
    securities: {},
    start_dates: {},
    sources: {},
    row_sources: [],
    roth: {},
    share_outs: [],
    import_near: [],
    update_near: [],
    adjust: [],
    skip_errors: false,
  });
  let options = $state<VanguardOptions>(fresh());
  // Holdings whose Adjust box was ticked or cleared by hand: a later
  // result leaves them as they are.
  const decided = new Set<string>();
  let preview = $state<VgPreview | null>(null);
  let result = $state<VgResult | null>(null);
  let batches = $state<ImportBatch[] | null>(null);
  let busy = $state<string | null>(null);
  let error = $state<string | null>(null);
  let allRows = $state(false);
  let rolledBack = $state<string | null>(null);

  const STATUS: Record<VgStatus, string> = {
    new: "Import",
    duplicate: "In the register",
    near: "Near match",
    before_start: "Before start",
    left_out: "Left out",
    paired: "Other side",
    error: "Cannot import",
  };

  // The securities list loads on first use; the preview's choices name them.
  $effect(() => {
    if (investState.securities.length === 0) void investState.loadSecurities();
  });

  const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

  async function work<T>(label: string, f: () => Promise<T>): Promise<T | undefined> {
    busy = label;
    error = null;
    try {
      return await f();
    } catch (e) {
      error = message(e);
      return undefined;
    } finally {
      busy = null;
    }
  }

  async function choose() {
    const paths = await commands.pickVanguardFiles(null);
    if (paths.length > 0) await openPaths(paths);
  }

  /** Other files: the answers given for the last ones do not apply. */
  function opened(p: VgPreview) {
    options = fresh();
    decided.clear();
    allRows = false;
    preview = p;
  }

  async function openPaths(paths: string[]) {
    result = null;
    await work("Reading…", async () => {
      opened(await call(commands.vanguardOpen(paths)));
    });
  }

  async function drop(files: File[]) {
    result = null;
    await work("Reading…", async () => {
      opened(await call(commands.vanguardOpenDropped(await Promise.all(files.map(dropped)))));
    });
  }

  async function refresh() {
    result = null;
    await work("Checking…", async () => {
      preview = await call(commands.vanguardPreview(options));
    });
  }

  async function run(dryRun: boolean) {
    const r = await work(dryRun ? "Testing…" : "Importing…", () => call(commands.vanguardRun(options, dryRun)));
    if (!r) return;
    result = r;
    // A gap under one share is likely rounding: ticked to adjust unless
    // already decided (MIG-205).
    for (const h of r.holdings) {
      const k = holdingKey(h);
      if (h.differs && h.adjust_action && h.small && !decided.has(k) && !adjusting(h)) {
        options.adjust = [...(options.adjust ?? []), { number: h.number, security: h.security }];
      }
    }
    await tick();
    document.getElementById("vg-result")?.scrollIntoView({ behavior: "smooth", block: "start" });
    if (r.committed) {
      preview = null;
      await everythingChanged();
    }
  }

  const holdingKey = (h: VgHoldingCheck) => `${h.number} ${h.security}`;
  const adjusting = (h: VgHoldingCheck) =>
    (options.adjust ?? []).some((x) => x.number === h.number && x.security === h.security);
  function setAdjust(h: VgHoldingCheck, on: boolean) {
    decided.add(holdingKey(h));
    const rest = (options.adjust ?? []).filter((x) => !(x.number === h.number && x.security === h.security));
    options.adjust = on ? [...rest, { number: h.number, security: h.security }] : rest;
  }

  function cancel() {
    if (preview) void call(commands.vanguardCancel());
    onclose();
  }

  // --- Answers --------------------------------------------------------

  const investmentAccounts = $derived(listsState.accounts.filter((a) => a.status === "open" && a.investment !== null));
  const rothAccounts = $derived(investmentAccounts.filter((a) => a.account_type === "roth_ira"));
  const sourceAccounts = $derived(listsState.accounts.filter((a) => a.status === "open" && a.investment === null));

  const targetKey = (t: Target | null) => (t === null ? "" : `${t.kind}:${t.id}`);
  function parseTarget(v: string): Target | null {
    const [kind, id] = v.split(":");
    if (kind === "account") return { kind: "account", id: Number(id) };
    if (kind === "category") return { kind: "category", id: Number(id) };
    return null;
  }

  function setAccount(a: VgAccountPreview, v: string) {
    options.accounts[a.number] = v === "" ? { kind: "skip" } : { kind: "existing", id: Number(v) };
    void refresh();
  }

  function setStart(a: VgAccountPreview, d: string | null) {
    options.start_dates[a.number] = d;
    void refresh();
  }

  function resetStart(a: VgAccountPreview) {
    delete options.start_dates[a.number];
    void refresh();
  }

  /** Section 1's choice for the row's account, by name: what a row uses
   * until one is chosen for it (#172). */
  function fromSection1(r: VgRow): string {
    const t = preview?.accounts.find((a) => a.number === r.account)?.source ?? null;
    if (t === null) return "Not chosen in section 1";
    const name = t.kind === "account" ? listsState.account(t.id)?.name : listsState.categoryPath(t.id);
    return `${name ?? ""} (from section 1)`;
  }

  function setSource(a: VgAccountPreview, v: string) {
    const t = parseTarget(v);
    if (t) options.sources[a.number] = t;
    else delete options.sources[a.number];
    void refresh();
  }

  function setRowSource(r: VgRow, v: string) {
    const t = parseTarget(v);
    options.row_sources = options.row_sources.filter((x) => x.row !== r.id);
    if (t) options.row_sources.push({ row: r.id, source: t });
    void refresh();
  }

  function setRoth(a: VgAccountPreview, v: string) {
    if (v === "") delete options.roth[a.number];
    else options.roth[a.number] = Number(v);
    void refresh();
  }

  function setSecurity(s: VgSecurityPreview, v: string) {
    if (v === "create") {
      options.securities[s.ticker] = { kind: "create", name: s.name, ticker: s.ticker, security_type: "mutual_fund" };
    } else {
      options.securities[s.ticker] = { kind: "existing", id: Number(v) };
    }
    void refresh();
  }

  function setCreate(s: VgSecurityPreview, name: string, type: SecurityType) {
    options.securities[s.ticker] = { kind: "create", name, ticker: s.ticker, security_type: type };
    void refresh();
  }

  function setShareOut(r: VgRow, choice: ShareOutChoice) {
    options.share_outs = options.share_outs.filter((x) => x.row !== r.id);
    options.share_outs.push({ row: r.id, choice });
    void refresh();
  }

  function shareOutMode(r: VgRow, mode: string) {
    if (mode === "transfer") {
      const to = investmentAccounts.find((a) => a.account_number !== r.account);
      if (to) setShareOut(r, { kind: "transfer", to: to.id });
    } else {
      const prior = r.share_out?.kind === "gift" ? r.share_out : null;
      setShareOut(r, { kind: "gift", price: prior?.price ?? null, to: prior?.to ?? null });
    }
  }

  // A near match: left out, imported as well, or the register entry
  // updated to Vanguard's figures (#101).
  function setNear(r: VgRow, choice: string) {
    const others = (ids: number[] | undefined) => (ids ?? []).filter((x) => x !== r.id);
    options.import_near = choice === "import" ? [...others(options.import_near), r.id] : others(options.import_near);
    options.update_near = choice === "update" ? [...others(options.update_near), r.id] : others(options.update_near);
    void refresh();
  }

  // A mapping problem (no line) always blocks; bad rows unless left out.
  const blocked = $derived(
    (preview?.errors.some((e) => e.line === null) ?? false) ||
      ((preview?.errors.length ?? 0) > 0 && !options.skip_errors),
  );
  const shownRows = $derived(
    preview?.rows.filter((r) => allRows || r.status === "new" || r.status === "near" || r.status === "error" || r.check) ?? [],
  );
  const range = (a: string | null, b: string | null) => (a && b ? `${displayDate(a)} – ${displayDate(b)}` : "");
  // The parts of the preview, listed at its top so none is missed.
  const sections = $derived(
    preview
      ? [
          { id: "vg-accounts", label: `Accounts (${preview.accounts.length})` },
          ...(preview.securities.length ? [{ id: "vg-securities", label: `Securities (${preview.securities.length})` }] : []),
          { id: "vg-rows", label: `Rows (${shownRows.length})` },
          ...(preview.errors.length ? [{ id: "vg-errors", label: `⚠ Cannot be imported (${preview.errors.length})` }] : []),
          ...(preview.warnings.length ? [{ id: "vg-notes", label: `Notes (${preview.warnings.length})` }] : []),
          ...(result ? [{ id: "vg-result", label: "Result" }] : []),
        ]
      : [],
  );
  const jump = (id: string) => document.getElementById(id)?.scrollIntoView({ behavior: "smooth", block: "start" });
  const where = (n: ImportNote) =>
    [n.account, n.line !== null ? `line ${n.line}` : ""].filter((x) => x !== "").join(", ");

  // --- All imports, QIF and Vanguard or Fidelity (MIG-080) ------------------------------------------

  async function showBatches() {
    result = null;
    await work("Loading…", async () => {
      batches = await call(commands.importBatches());
    });
  }

  async function rollBack(b: ImportBatch) {
    const check = await work("Checking…", () => call(commands.importRollbackCheck(b.id)));
    if (!check || !(await confirmRollback(b, check))) return;
    const r = await work("Rolling back…", () => call(commands.importRollback(b.id)));
    if (!r) return;
    batches = await call(commands.importBatches());
    rolledBack = rollbackDone(r);
    await everythingChanged();
  }
</script>

<Modal help="investments/import-from-vanguard-or-fidelity" title={batches ? "All imports" : "Import from Vanguard or Fidelity"} fit onclose={cancel}>
  {#if batches}
    <AllImports {batches} busy={busy !== null} {rolledBack} onrollback={(b) => void rollBack(b)} onback={() => (batches = null)} />
  {:else if result?.committed}
    <!-- Done: only the result below. -->
  {:else if !preview}
    <p>
      Choose one or more transaction downloads from Vanguard or Fidelity (CSV, or QFX/OFX). Each account in them goes to the investment
      account with the same account number. Rows already in a register are left out. Nothing is imported until you check and
      confirm.
    </p>
    <p>
      <strong>From Vanguard, use the QFX (Quicken) download. If the dates include a Roth conversion, use the CSV instead</strong>:
      Vanguard's QFX can leave conversions out.
    </p>
    <FileDrop
      label="Drop Vanguard or Fidelity downloads here"
      button="Choose files…"
      multiple
      disabled={busy !== null}
      onchoose={() => void choose()}
      ondropfiles={(f) => void drop(f)}
      ondroppaths={(p) => void openPaths(p)}
    />
    <p class="row">
      <button type="button" onclick={showBatches} disabled={busy !== null}>All imports…</button>
    </p>
  {:else}
    <table class="facts">
      <tbody>
        <tr><th>Files</th><td>{preview.files.join(", ")}</td></tr>
        <tr><th>Dates</th><td>{range(preview.first_date, preview.last_date)}</td></tr>
        <tr>
          <th>Transactions</th>
          <td>
            {preview.transactions} to import; {preview.duplicates} already in the registers{preview.changed
              ? ` (⚠ ${preview.changed} with other figures)`
              : ""}, {preview.near} near matches, {preview.before_start} before the start dates{preview.late
              ? ` (⚠ ${preview.late} not in the registers)`
              : ""}, {preview.left_out} left out
          </td>
        </tr>
      </tbody>
    </table>
    {#if preview.imported_before}
      <p role="alert"><strong>⚠ These files were imported before ({preview.imported_before}).</strong></p>
    {/if}
    <nav class="sections" aria-label="Parts of the preview">
      <span>{sections.length} parts:</span>
      {#each sections as x, i (x.id)}
        <button type="button" class="link" onclick={() => jump(x.id)}>{i + 1}. {x.label}</button>
      {/each}
    </nav>

    <h3 class="sect" id="vg-accounts">1. Accounts <span>({preview.accounts.length})</span></h3>
    <ScrollBox label="Accounts">
      <table>
        <thead>
          <tr>
            <th>Account number</th><th>Import into</th><th class="num">Rows</th><th>Start date</th><th>Money from / to</th>
            <th>Converts to</th><th class="num">New</th><th class="num">In register</th><th class="num">Near</th>
          </tr>
        </thead>
        <tbody>
          {#each preview.accounts as a (a.number)}
            <tr class:off={a.choice.kind === "skip"}>
              <td>{a.number}<br /><small>{range(a.first_date, a.last_date)}</small></td>
              <td>
                <select aria-label={`Import ${a.number} into`} value={a.choice.kind === "existing" ? a.choice.id : ""} onchange={(e) => setAccount(a, e.currentTarget.value)}>
                  <option value="">Skip</option>
                  {#each investmentAccounts as x (x.id)}<option value={x.id}>{x.name}</option>{/each}
                </select>
                {#if a.choice.kind === "existing"}<br /><small>{a.mmf_cash ? "Money market as cash" : "Money market as a security"}</small>{/if}
              </td>
              <td class="num">{a.rows}</td>
              <td>
                {#if a.choice.kind === "existing"}
                  <div class="choice">
                    {#if a.start_date !== null}
                      <DatePicker label={`Start date for ${a.number}`} value={a.start_date} today={listsState.today} onchange={(d) => setStart(a, d)} />
                    {/if}
                    <label class="inline">
                      <input type="checkbox" aria-label={`No start date for ${a.number}`} checked={a.start_date === null} onchange={(e) => setStart(a, e.currentTarget.checked ? null : (a.default_start ?? listsState.today))} />
                      None
                    </label>
                    {#if a.number in options.start_dates}
                      <button type="button" class="link" onclick={() => resetStart(a)} title="5 days before the newest transaction already in the account">Default</button>
                    {/if}
                  </div>
                {/if}
              </td>
              <td>
                {#if a.source_needed || a.source !== null}
                  <select aria-label={`Money from / to for ${a.number}`} value={targetKey(a.source)} onchange={(e) => setSource(a, e.currentTarget.value)}>
                    <option value="">Choose…</option>
                    <optgroup label="Accounts">
                      {#each sourceAccounts as x (x.id)}<option value={`account:${x.id}`}>{x.name}</option>{/each}
                    </optgroup>
                    <optgroup label="Categories">
                      {#each listsState.categories as c (c.id)}<option value={`category:${c.id}`}>{listsState.categoryPath(c.id)}</option>{/each}
                    </optgroup>
                  </select>
                {/if}
              </td>
              <td>
                {#if a.roth_needed}
                  <select aria-label={`Conversion target for ${a.number}`} value={a.roth ?? ""} onchange={(e) => setRoth(a, e.currentTarget.value)}>
                    <option value="">Choose…</option>
                    {#each rothAccounts as x (x.id)}<option value={x.id}>{x.name}</option>{/each}
                  </select>
                {/if}
              </td>
              <td class="num">{a.new}</td>
              <td class="num">{a.duplicates}</td>
              <td class="num">{a.near}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </ScrollBox>

    {#if preview.securities.length}
      <h3 class="sect" id="vg-securities">{sections.findIndex((x) => x.id === "vg-securities") + 1}. Securities <span>({preview.securities.length})</span></h3>
      <ScrollBox label="Securities">
        <table>
          <thead><tr><th>Ticker</th><th class="num">Rows</th><th>Import as</th></tr></thead>
          <tbody>
            {#each preview.securities as s (s.ticker)}
              <tr class:off={s.used === 0}>
                <td>{s.ticker}</td>
                <td class="num">{s.used}</td>
                <td class="choice">
                  <select aria-label={`Security for ${s.ticker}`} value={s.choice.kind === "existing" ? s.choice.id : "create"} onchange={(e) => setSecurity(s, e.currentTarget.value)}>
                    <option value="create">New security</option>
                    {#each investState.securities as x (x.id)}<option value={x.id}>{investState.label(x.id)}</option>{/each}
                  </select>
                  {#if s.choice.kind === "create"}
                    {@const ch = s.choice}
                    <input aria-label={`Name for ${s.ticker}`} value={ch.name} onchange={(e) => setCreate(s, e.currentTarget.value, ch.security_type)} />
                    <select aria-label={`Security type for ${s.ticker}`} value={ch.security_type} onchange={(e) => setCreate(s, ch.name, e.currentTarget.value as SecurityType)}>
                      {#each SECURITY_TYPES as [t, label] (t)}<option value={t}>{label}</option>{/each}
                    </select>
                  {/if}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </ScrollBox>
    {/if}

    <h3 class="sect" id="vg-rows">{sections.findIndex((x) => x.id === "vg-rows") + 1}. Rows <span>({shownRows.length} of {preview.rows.length})</span></h3>
    <label class="inline">
      <input type="checkbox" bind:checked={allRows} /> Show all {preview.rows.length} rows (also those left out)
    </label>
    <ScrollBox label="Rows" max="40vh">
      <table>
        <thead>
          <tr>
            <th>Account</th><th>Date</th><th>File says</th><th>Enters</th><th>Security</th><th class="num">Shares</th>
            <th class="num">Price</th><th class="num">Amount</th><th>Status</th><th>Note</th>
          </tr>
        </thead>
        <tbody>
          {#each shownRows as r (r.id)}
            <tr class:off={!(r.status === "new" || (r.status === "near" && (r.chosen || r.update)))} class:bad={r.status === "error"}>
              <td>{r.account}</td>
              <td>{displayDate(r.date)}</td>
              <td>{r.vanguard}</td>
              <td>{r.action}</td>
              <td>{r.security ?? ""}</td>
              <td class="num">{r.quantity !== null ? formatQuantity(r.quantity) : ""}</td>
              <td class="num">{r.price !== null ? formatPrice(r.price) : ""}{r.price_from_list ? " ⚠" : ""}</td>
              <td class="num">{r.amount !== null ? formatMoney(r.amount) : ""}</td>
              <td>
                {#if r.status === "near"}
                  <select
                    aria-label="Near match"
                    value={r.update ? "update" : r.chosen ? "import" : "leave"}
                    onchange={(e) => setNear(r, e.currentTarget.value)}
                  >
                    <option value="leave">Leave out</option>
                    <option value="import">Import as well</option>
                    <option value="update">Update register entry</option>
                  </select>
                {:else}
                  {r.check ? "⚠ " : ""}{STATUS[r.status]}
                {/if}
              </td>
              <td class="note-cell">
                {r.note}
                {#if r.choose_lots}<small>Lots first in, first out: edit it afterwards to choose them.</small>{/if}
                {#if r.price_from_list}<small>Price from the price list: check it against the receipt.</small>{/if}
                {#if r.share_out}
                  {@const so = r.share_out}
                  <div class="choice">
                    <select aria-label={`Transfer on ${r.date} as`} value={so.kind} onchange={(e) => shareOutMode(r, e.currentTarget.value)}>
                      <option value="gift">Gift (Shares removed)</option>
                      <option value="transfer">Transfer to account</option>
                    </select>
                    {#if so.kind === "gift"}
                      <input class="price" aria-label={`Price per share on ${r.date}`} placeholder="Price" value={so.price ?? ""} onchange={(e) => setShareOut(r, { ...so, price: e.currentTarget.value.trim() || null })} />
                      <select aria-label={`Given to on ${r.date}`} value={targetKey(so.to)} onchange={(e) => setShareOut(r, { ...so, to: parseTarget(e.currentTarget.value) })}>
                        <option value="">(no category)</option>
                        {#each listsState.categories as c (c.id)}<option value={`category:${c.id}`}>{listsState.categoryPath(c.id)}</option>{/each}
                      </select>
                    {:else}
                      <select aria-label={`Transfer on ${r.date} to`} value={so.to} onchange={(e) => setShareOut(r, { kind: "transfer", to: Number(e.currentTarget.value) })}>
                        {#each investmentAccounts as x (x.id)}<option value={x.id}>{x.name}</option>{/each}
                      </select>
                    {/if}
                  </div>
                {/if}
                {#if r.source !== null && (r.action === "Cash in" || r.action === "Cash out") && r.status !== "duplicate"}
                  <select aria-label={`Money from / to on ${r.date}`} value={targetKey(options.row_sources.find((x) => x.row === r.id)?.source ?? null)} onchange={(e) => setRowSource(r, e.currentTarget.value)}>
                    <option value="">{fromSection1(r)}</option>
                    {#each sourceAccounts as x (x.id)}<option value={`account:${x.id}`}>{x.name}</option>{/each}
                    {#each listsState.categories as c (c.id)}<option value={`category:${c.id}`}>{listsState.categoryPath(c.id)}</option>{/each}
                  </select>
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </ScrollBox>

    {#if preview.errors.length}
      <h3 class="sect bad" id="vg-errors">{sections.findIndex((x) => x.id === "vg-errors") + 1}. ⚠ Cannot be imported <span>({preview.errors.length})</span></h3>
      <ScrollBox label="Cannot be imported" max="20vh">
        <table class="notes bad"><tbody>
          {#each preview.errors as n, i (i)}<tr><td>{where(n)}</td><td>{displayDatesIn(n.message)}</td></tr>{/each}
        </tbody></table>
      </ScrollBox>
      <label class="inline">
        <input type="checkbox" bind:checked={options.skip_errors} /> Import the rest and leave these rows out
      </label>
    {/if}
    {#if preview.warnings.length}
      <h3 class="sect" id="vg-notes">{sections.findIndex((x) => x.id === "vg-notes") + 1}. Notes <span>({preview.warnings.length})</span></h3>
      <ScrollBox label="Notes" max="20vh">
        <table class="notes"><tbody>
          {#each preview.warnings as n, i (i)}<tr><td>{where(n)}</td><td>{displayDatesIn(n.message)}</td></tr>{/each}
        </tbody></table>
      </ScrollBox>
    {/if}
  {/if}

  {#if result}
    <h3 class="sect" class:good={result.committed || (result.dry_run && (result.errors.length === 0 || options.skip_errors))} id="vg-result">
      {result.committed
        ? `✓ Imported ${result.transactions} transactions${result.updated ? `, updated ${result.updated} register entries` : ""}${result.adjustments ? `, adjusted ${result.adjustments} holdings` : ""} (import #${result.batch}).`
        : result.dry_run && (result.errors.length === 0 || options.skip_errors)
          ? `Test import: ${result.transactions} transactions would be imported${result.updated ? `, ${result.updated} register entries updated` : ""}${result.adjustments ? `, ${result.adjustments} holdings adjusted` : ""}. Nothing was written.`
          : `Not imported: ${result.errors.length} row(s) cannot be imported. Nothing was written.`}
    </h3>
    {#if result.securities_created > 0}<p>New securities: {result.securities_created}.</p>{/if}
    {#if result.holdings.length || result.cash.length}
      <table>
        <thead><tr><th></th><th>Account</th><th>Holding</th><th class="num">Vanguard</th><th class="num">Kansha</th><th>Adjust</th></tr></thead>
        <tbody>
          {#each result.holdings as h (`${h.number} ${h.security}`)}
            <tr>
              <td class="mark">{h.adjusted ? "✓" : h.differs ? "≠" : ""}</td><td>{h.number}</td><td class:b={h.differs}>{h.security}</td>
              <td class="num">{h.file}</td><td class="num" class:b={h.differs}>{h.book}</td>
              <td>
                {#if h.differs && h.adjust_action}
                  {@const what = `${h.adjust_action} ${h.adjust_quantity}${h.price ? ` @ ${h.price}` : ""}`}
                  {#if result.committed}
                    {h.adjusted ? what : ""}
                  {:else}
                    <label class="inline">
                      <input type="checkbox" checked={adjusting(h)} onchange={(e) => setAdjust(h, e.currentTarget.checked)} />
                      {what}
                    </label>
                  {/if}
                  {#if h.adjusted}
                    <!-- Brought to the file's shares: nothing to look for. -->
                  {:else if h.unposted.length}
                    <small>
                      The file's balance probably doesn't include {h.unposted.map((u) => `${u.action} ${displayDate(u.date)}`).join(", ")} yet: leave it unticked.
                    </small>
                  {:else if !h.small}<small>Probably a missing transaction: look for it first.</small>{/if}
                {:else if h.differs}
                  <small>Cannot adjust: {h.price ? "no such security in Kansha" : "no price in the file"}.</small>
                {/if}
              </td>
            </tr>
          {/each}
          {#each result.cash as c (c.number)}
            <tr>
              <td class="mark">{c.differs ? "≠" : ""}</td><td>{c.number}</td><td class:b={c.differs}>Cash</td>
              <td class="num">{formatMoney(c.file)}</td><td class="num" class:b={c.differs}>{formatMoney(c.book)}</td><td></td>
            </tr>
          {/each}
        </tbody>
      </table>
      <p class="note">
        Shares and cash after the import, before any adjustment, against the holdings part of the files.
        {#if !result.committed && result.holdings.some((h) => h.differs && h.adjust_action)}
          A ticked holding is adjusted when you import: shares added or removed, dated today, at Vanguard's price.
        {/if}
      </p>
    {/if}
    {#if result.notes.length}
      <ul class="notes" aria-label="Notes on the holdings">
        {#each result.notes as n, i (i)}<li>{where(n)}{where(n) ? ": " : ""}{displayDatesIn(n.message)}</li>{/each}
      </ul>
    {/if}
    {#if result.lots_to_choose.length}
      <h3>Lots to choose</h3>
      <p>These accounts choose lots by hand. The import took the oldest lots first; edit each to choose its lots:</p>
      <ul class="notes">
        {#each result.lots_to_choose as l (l.txn)}<li>{displayDate(l.date)} {l.action} {l.security}</li>{/each}
      </ul>
    {/if}
    {#if result.errors.length}
      <ul class="notes bad">
        {#each result.errors as n, i (i)}<li>{where(n)}{where(n) ? ": " : ""}{displayDatesIn(n.message)}</li>{/each}
      </ul>
    {/if}
  {/if}

  {#if error}<p class="err" role="alert">{error}</p>{/if}
  {#if busy}<p role="status">{busy}</p>{/if}
  {#if !batches}
    <div class="buttons">
      <!-- Import only after a test import of the answers as they are:
           any answer that changes the preview clears the result. -->
      {#if preview && !result}
        <button type="button" onclick={() => run(true)} disabled={busy !== null}>Test import</button>
      {:else if preview && result && !result.committed}
        <button type="button" onclick={() => run(false)} disabled={busy !== null || blocked}>Import</button>
      {/if}
      <button type="button" onclick={cancel} disabled={busy !== null}>{result?.committed ? "Close" : "Cancel"}</button>
    </div>
  {/if}
</Modal>

<style>
  .row {
    display: flex;
    gap: 0.5rem;
    flex-wrap: wrap;
  }
  .facts th {
    text-align: right;
    font-weight: normal;
    padding-right: 0.75rem;
    opacity: 0.8;
  }
  table {
    border-collapse: collapse;
  }
  th,
  td {
    text-align: left;
    padding: 0.1rem 0.5rem;
    vertical-align: top;
  }
  .num {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .choice {
    display: flex;
    gap: 0.25rem;
    flex-wrap: nowrap;
    align-items: center;
  }
  .note-cell small {
    display: block;
    opacity: 0.8;
  }
  .price {
    width: 6rem;
  }
  p,
  h3,
  .notes {
    contain: inline-size;
  }
  .off td {
    opacity: 0.6;
  }
  h3 {
    font-size: var(--fs-register);
    margin: 0.75rem 0 0.25rem;
  }
  /* Each part of the preview starts on a band, so the parts read as
     parts and the next one is plain to see. */
  h3.sect {
    margin: 1.25rem 0 0.35rem;
    padding: 0.3rem 0.6rem;
    background: var(--head-bg);
    color: var(--head-fg);
    border-left: 4px solid var(--focus-ring, var(--line));
    scroll-margin-top: 0.5rem;
  }
  h3.sect span {
    font-weight: normal;
    opacity: 0.85;
  }
  h3.sect.bad {
    border-left-color: var(--bad);
  }
  h3.sect.good {
    border-left-color: var(--good);
  }
  .sections {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 0.75rem;
    align-items: baseline;
    margin: 0.5rem 0;
    padding: 0.3rem 0.6rem;
    border: 1px solid var(--line-soft);
    font-size: var(--fs-small);
  }
  .notes {
    width: 100%;
    font-size: var(--fs-small);
  }
  .bad,
  .err {
    color: var(--bad);
  }
  .mark {
    width: 1.5rem;
    font-weight: bold;
  }
  .b {
    font-weight: bold;
  }
  .inline {
    display: inline-flex;
    gap: 0.25rem;
    align-items: center;
  }
  .link {
    background: none;
    border: none;
    padding: 0;
    text-decoration: underline;
    cursor: pointer;
  }
  .note {
    opacity: 0.8;
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    align-items: center;
    gap: 0.5rem;
    margin-top: 0.75rem;
    flex-wrap: wrap;
  }
</style>
