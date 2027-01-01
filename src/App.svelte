<script lang="ts">
  import type { Component } from "svelte";
  import { onMount } from "svelte";
  import { selectOnFocus } from "./lib/ui/selectOnFocus";
  import { installFindKey, installHelpKey } from "./lib/ui/findKey";
  import { installUndoKey } from "./lib/ui/undoKey";
  import Account from "./views/Account.svelte";
  import Accounts from "./views/Accounts.svelte";
  import AccountModal from "./lib/components/AccountModal.svelte";
  import LoanModal from "./lib/components/LoanModal.svelte";
  import ConfirmDialog from "./lib/components/ConfirmDialog.svelte";
  import Tour from "./lib/components/Tour.svelte";
  import HelpPopup from "./lib/components/HelpPopup.svelte";
  import { helpPopup } from "./lib/state/helpPopup.svelte";
  import { confirmState } from "./lib/state/confirm.svelte";
  import { tourState } from "./lib/state/tour.svelte";
  import { statusState } from "./lib/state/status.svelte";
  import DueDialog from "./lib/components/DueDialog.svelte";
  import ReviewEntries from "./lib/components/entries/ReviewEntries.svelte";
  import EntriesImportModal from "./lib/components/entries/EntriesImportModal.svelte";
  import HistoryModal from "./lib/components/HistoryModal.svelte";
  import AboutModal from "./lib/components/AboutModal.svelte";
  import NewVersionModal from "./lib/components/NewVersionModal.svelte";
  import PriceImportModal from "./lib/components/invest/PriceImportModal.svelte";
  import ImportModal from "./lib/components/import/ImportModal.svelte";
  import VanguardImportModal from "./lib/components/import/VanguardImportModal.svelte";
  import BankImportModal from "./lib/components/import/BankImportModal.svelte";
  import IntegrityModal from "./lib/components/IntegrityModal.svelte";
  import FindReplaceModal from "./lib/components/FindReplaceModal.svelte";
  import DataCleanupModal from "./lib/components/DataCleanupModal.svelte";
  import ScheduleModal from "./lib/components/ScheduleModal.svelte";
  import NavBarModal from "./lib/components/NavBarModal.svelte";
  import SettingsModal from "./lib/components/SettingsModal.svelte";
  import AccountBar from "./lib/components/shell/AccountBar.svelte";
  import AccountPanel from "./lib/components/shell/AccountPanel.svelte";
  import Dock from "./lib/components/shell/Dock.svelte";
  import WindowFrame from "./lib/components/shell/WindowFrame.svelte";
  import ReportWindow from "./lib/components/reports/ReportWindow.svelte";
  import SavedReportsModal from "./lib/components/reports/SavedReportsModal.svelte";
  import BudgetWindow from "./lib/components/budget/BudgetWindow.svelte";
  import BudgetNameModal from "./lib/components/budget/BudgetNameModal.svelte";
  import BudgetCategoriesModal from "./lib/components/budget/BudgetCategoriesModal.svelte";
  import { BUDGET_WINDOW, budgetState } from "./lib/state/budget.svelte";
  import MenuBar from "./lib/components/shell/MenuBar.svelte";
  import NavBar from "./lib/components/shell/NavBar.svelte";
  import ThemePicker from "./lib/components/shell/ThemePicker.svelte";
  import { openHelp, runAction, undoLast } from "./lib/shell/actions";
  import DbKeyModal from "./lib/components/backup/DbKeyModal.svelte";
  import PassphraseModal from "./lib/components/backup/PassphraseModal.svelte";
  import RemovePassphraseModal from "./lib/components/backup/RemovePassphraseModal.svelte";
  import SetPassphraseModal from "./lib/components/backup/SetPassphraseModal.svelte";
  import RestoreModal from "./lib/components/backup/RestoreModal.svelte";
  import VerifyBackupModal from "./lib/components/backup/VerifyBackupModal.svelte";
  import { guardWindowClose } from "./lib/shell/nav";
  import { syncPopupColors } from "./lib/shell/popupColors";
  import { startBook } from "./lib/shell/startup";
  import { bookState } from "./lib/state/book.svelte";
  import StartScreen from "./views/StartScreen.svelte";
  import { fullWindow } from "./lib/shell/windowsize";
  import { isPanel, type PanelKind } from "./lib/shell/panels";
  import InvExportModal from "./lib/components/invest/InvExportModal.svelte";
  import { MENUS, budgetItems, savedReportItems, type Menu, type MenuItem } from "./lib/shell/menus";
  import { recentItems } from "./lib/shell/books";
  import NewBookModal from "./lib/components/books/NewBookModal.svelte";
  import RenameBookModal from "./lib/components/books/RenameBookModal.svelte";
  import { commands } from "./lib/api";
  import type { RecentBook } from "./lib/types/bindings";
  import { dialogState } from "./lib/state/dialogs.svelte";
  import { entriesState, reviewLabel } from "./lib/state/entries.svelte";
  import { listsState } from "./lib/state/lists.svelte";
  import { REPORT_WINDOW, reportState } from "./lib/state/reports.svelte";
  import { SEARCH_WINDOW } from "./lib/state/search.svelte";
  import { settingsState } from "./lib/state/settings.svelte";
  import { applyTheme, themeState } from "./lib/state/theme.svelte";
  import { viewState } from "./lib/state/view.svelte";
  import { windowState } from "./lib/state/windows.svelte";
  import Calendar from "./views/Calendar.svelte";
  import Insights from "./views/Insights.svelte";
  import Investments from "./views/Investments.svelte";
  import EmptyBook from "./views/EmptyBook.svelte";
  import Manage from "./views/Manage.svelte";
  import Reconcile from "./views/Reconcile.svelte";
  import Scheduled from "./views/Scheduled.svelte";
  import Search from "./views/Search.svelte";
  import Guide from "./views/Guide.svelte";

  // The theme and base font size go on <html> (src/css/themes, base.css).
  $effect(() => {
    applyTheme(document.documentElement, themeState.theme, themeState.fontSize, themeState.font);
    // Open dropdown lists follow the theme too (NFR-080, #18).
    void syncPopupColors(document.documentElement, themeState.fontSize);
  });
  // Every text field selects its contents on focus, so typing replaces it.
  onMount(() => selectOnFocus(document));
  onMount(() => installUndoKey(document, () => void undoLast()));
  onMount(() => installFindKey(document));
  onMount(() => installHelpKey(document, openHelp));
  // Entries from the command line wait in the book's inbox: read it
  // when files arrive (the app watches it) and whenever the window gets
  // focus (CLI-040).
  onMount(() => {
    let stop: (() => void) | undefined;
    let unlisten: (() => void) | undefined;
    let unlistenSheet: (() => void) | undefined;
    void import("@tauri-apps/api/window")
      .then(({ getCurrentWindow }) =>
        getCurrentWindow().onFocusChanged(({ payload: focused }) => {
          if (!focused || !bookState.open || !started) return;
          void listsState.refreshToday();
          void entriesState.readInbox();
        }),
      )
      .then((un) => (stop = un))
      .catch(() => {
        /* not running inside Tauri */
      });
    void import("@tauri-apps/api/event")
      .then(({ listen }) =>
        listen("inbox-changed", () => {
          if (bookState.open && started) void entriesState.readInbox();
        }),
      )
      .then((un) => (unlisten = un))
      .catch(() => {
        /* not running inside Tauri */
      });
    // The holdings file written after a change (INV-085).
    void import("@tauri-apps/api/event")
      .then(({ listen }) =>
        listen<string>("holdings-export-failed", ({ payload }) =>
          statusState.show(`The holdings file was not written: ${payload}`, "alert"),
        ),
      )
      .then((un) => (unlistenSheet = un))
      .catch(() => {
        /* not running inside Tauri */
      });
    return () => {
      stop?.();
      unlisten?.();
      unlistenSheet?.();
    };
  });
  // The close box asks to save changed reports, like File > Exit.
  onMount(() => void guardWindowClose());

  // Nothing loads until a book is open (SECU-020): the start screen shows
  // until then.
  onMount(() => void bookState.refresh());

  // File > Recent lists the recent books; the window title names the book.
  let recent = $state<RecentBook[]>([]);
  $effect(() => {
    if (bookState.open) void commands.bookRecent().then((r) => (recent = r));
  });
  // Reports > Saved Reports lists the folders of saved reports.
  $effect(() => {
    if (bookState.open) void reportState.refreshSaved().catch(() => {});
  });
  function fill(i: MenuItem): MenuItem {
    if (i.id === "file.recent") return { ...i, items: recentItems(recent) };
    if (i.id === "file.review_entries") return { ...i, label: reviewLabel(entriesState.count) };
    if (i.id === "reports.saved_menu" && i.items)
      return { ...i, items: savedReportItems(reportState.folders, reportState.savedList, i.items[i.items.length - 1]) };
    return i;
  }
  // The Budget menu lists the budgets by name (BUD-020).
  $effect(() => {
    if (bookState.open) void budgetState.refresh().catch(() => {});
  });
  const menus = $derived<Menu[]>(
    MENUS.map((m) =>
      m.id === "budget" ? { ...m, items: budgetItems(m.items[0], budgetState.list) } : { ...m, items: m.items.map(fill) },
    ),
  );
  $effect(() => {
    const name = bookState.status?.name;
    const title = name ? `${name} — Kansha` : "Kansha";
    document.title = title;
    void import("@tauri-apps/api/window")
      .then(({ getCurrentWindow }) => getCurrentWindow().setTitle(title))
      .catch(() => {
        /* not running inside Tauri */
      });
  });
  $effect(() => {
    if (bookState.open) void fullWindow();
  });
  let started = false;
  $effect(() => {
    if (bookState.open && !started) {
      started = true;
      void startBook();
    }
  });

  const views: Record<string, Component> = {
    insights: Insights,
    account: Account,
    manage: Manage,
    guide: Guide,
  };
  const View = $derived(views[viewState.current]);
  const panels: Record<PanelKind, Component> = {
    calendar: Calendar,
    scheduled: Scheduled,
    accounts: Accounts,
    reconcile: Reconcile,
    investments: Investments,
    review: ReviewEntries,
  };
  /** The window on top, when one is showing. */
  const win = $derived(windowState.shown === null ? undefined : windowState.get(windowState.shown));
  const report = $derived(win?.kind === REPORT_WINDOW ? reportState.get(win.id) : undefined);
</script>

{#if !bookState.open}
<StartScreen />
{:else}
<!-- During the tour nothing here can be used, but for a question asked. -->
<div class="app" inert={tourState.isOpen && confirmState.message === null} style:--account-panel-w={settingsState.accountPanelCss}>
  <MenuBar {menus} onselect={runAction}>
    <div class="bar-end">
      <span class="book" title={bookState.status?.db_path}>{bookState.status?.name}</span>
      <ThemePicker />
    </div>
  </MenuBar>
  <NavBar />
  <AccountBar />
  {#if listsState.error}<p class="err">{listsState.error}</p>{/if}
  {#if dialogState.account !== undefined}
    {#key dialogState.account?.id ?? "new"}<AccountModal account={dialogState.account} />{/key}
  {/if}
  {#if dialogState.history}<HistoryModal entity={dialogState.history.entity} id={dialogState.history.id} />{/if}
  {#if dialogState.integrity}<IntegrityModal />{/if}
  {#if dialogState.settings}<SettingsModal />{/if}
  {#if dialogState.about}<AboutModal />{/if}
  {#if dialogState.newVersion}<NewVersionModal onclose={() => (dialogState.newVersion = false)} />{/if}
  {#if dialogState.priceImport}<PriceImportModal onclose={() => (dialogState.priceImport = false)} />{/if}
  {#if dialogState.qifImport}<ImportModal onclose={() => (dialogState.qifImport = false)} />{/if}
  {#if dialogState.bankImport}<BankImportModal onclose={() => (dialogState.bankImport = false)} />{/if}
  {#if dialogState.vanguardImport}<VanguardImportModal onclose={() => (dialogState.vanguardImport = false)} />{/if}
  {#if dialogState.investmentExport}<InvExportModal onclose={() => (dialogState.investmentExport = false)} />{/if}
  {#if dialogState.allExport}<InvExportModal all onclose={() => (dialogState.allExport = false)} />{/if}
  {#if dialogState.navbar}<NavBarModal />{/if}
  {#if dialogState.due}<DueDialog />{/if}
  {#if dialogState.loan !== undefined}{#key dialogState.loan}<LoanModal account={dialogState.loan} />{/key}{/if}
  {#if dialogState.entriesImport}<EntriesImportModal onclose={() => (dialogState.entriesImport = false)} />{/if}
  {#if dialogState.schedule !== undefined}
    {#key dialogState.schedule.id ?? `new-${dialogState.schedule.start}`}
      <ScheduleModal
        id={dialogState.schedule.id}
        fields={dialogState.schedule.fields}
        start={dialogState.schedule.start}
      />
    {/key}
  {/if}
  {#if reportState.savedOpen}
    <SavedReportsModal
      onopen={(r) => {
        reportState.savedOpen = false;
        void reportState.openSaved(r);
      }}
      onclose={() => (reportState.savedOpen = false)}
    />
  {/if}
  {#if budgetState.naming}<BudgetNameModal />{/if}
  {#if budgetState.choosing !== null}<BudgetCategoriesModal onsaved={() => (budgetState.version += 1)} />{/if}
  <ConfirmDialog />
  {#if dialogState.restore}
    <!-- A restored book starts over: reload, as after unlocking. -->
    <RestoreModal
      start={settingsState.backupFolder}
      onclose={() => (dialogState.restore = false)}
      ondone={() => location.reload()}
    />
  {/if}
  {#if dialogState.verify}
    <VerifyBackupModal start={settingsState.backupFolder} onclose={() => (dialogState.verify = false)} />
  {/if}
  {#if dialogState.newBook}<NewBookModal onclose={() => (dialogState.newBook = false)} />{/if}
  {#if dialogState.findReplace}<FindReplaceModal onclose={() => (dialogState.findReplace = false)} />{/if}
  {#if dialogState.dataCleanup}<DataCleanupModal onclose={() => (dialogState.dataCleanup = false)} />{/if}
  {#if dialogState.renameBook}<RenameBookModal onclose={() => (dialogState.renameBook = false)} />{/if}
  {#if dialogState.passphrase}<PassphraseModal onclose={() => (dialogState.passphrase = false)} />{/if}
  {#if dialogState.removePassphrase}
    <RemovePassphraseModal onclose={() => (dialogState.removePassphrase = false)} />
  {/if}
  {#if dialogState.setPassphrase}<SetPassphraseModal onclose={() => (dialogState.setPassphrase = false)} />{/if}
  {#if dialogState.dbKey}<DbKeyModal onclose={() => (dialogState.dbKey = false)} />{/if}
  <div class="body" class:right={settingsState.accountPanelSide === "right"}>
    {#if settingsState.accountPanelOpen && !listsState.isEmptyBook}
      <AccountPanel />
    {/if}
    <main>
      {#if listsState.isEmptyBook && !win && viewState.current === "insights"}
        <EmptyBook />
      {:else if win}
        {#key win.id}
          <WindowFrame id={win.id}>
            {#if report}
              <ReportWindow inst={report} />
            {:else if win.kind === BUDGET_WINDOW}
              <BudgetWindow id={win.id} />
            {:else if win.kind === SEARCH_WINDOW}
              <Search />
            {:else if isPanel(win.kind)}
              {@const Panel = panels[win.kind]}
              <Panel />
            {/if}
          </WindowFrame>
        {/key}
      {:else if View}
        <View />
      {/if}
    </main>
  </div>
  <Dock />
</div>
{#if tourState.isOpen}<Tour />{/if}
{/if}
<!-- Over everything, the start screen and dialogs too (#86). -->
{#if helpPopup.isOpen}<HelpPopup />{/if}

<style>
  /* Global element styles are in src/css/base.css; colors and the font
     family in src/css/themes. */
  /* The open book's name, muted, left of the theme pickers. */
  .bar-end {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 1rem;
    min-width: 0;
  }
  .book {
    opacity: 0.75;
    font-size: var(--fs-small);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 20rem;
  }
  .app {
    position: fixed;
    inset: 0;
    display: flex;
    flex-direction: column;
  }
  .body {
    display: flex;
    flex: 1;
    min-height: 0;
  }
  .body.right {
    flex-direction: row-reverse;
  }
  main {
    /* Less on top: the Accounts bar above makes up the rest. */
    padding: 0.5rem 1rem 1rem;
    flex: 1;
    min-width: 0;
    min-height: 0;
    overflow: auto;
    display: flex;
    flex-direction: column;
  }
  .err {
    color: var(--bad);
    margin: 0.5rem;
  }
  /* Printing (RPT-050) shows only the view: no menus, bars, or account
     list, and nothing clipped by the fixed window. */
  @media print {
    .app {
      position: static;
      display: block;
    }
    .app > :global(:not(.body)),
    .body > :global(:not(main)),
    :global(.no-print) {
      display: none !important;
    }
    .body,
    main {
      display: block;
      overflow: visible;
      padding: 0;
    }
  }
</style>
