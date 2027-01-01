//! Schedules: creation, enter, skip, one-time edits, series edits,
//! auto-entry, due list, calendar, projection (REC-010 … REC-160,
//! CAL-010 … CAL-050).

use kansha_core::accounts::{AccountId, AccountType};
use kansha_core::categories::{CategoryId, CategoryKind, PayeeFields};
use kansha_core::invest::{InvAction, InvInput};
use kansha_core::ledger::{self, Target, TxnSource};
use kansha_core::persistence::audit::AuditEntity;
use kansha_core::persistence::{Origin, audit, payees, schedules};
use kansha_core::schedule::{
    self, AmountType, Direction, End, EnterEdits, EntryMode, Frequency, OccurrenceStatus,
    Recurrence, ScheduleFields, ScheduleId, ScheduleLine, ScheduleStatus, WeekendRule,
};
use kansha_core::testkit::Book;
use kansha_core::{Error, FixedClock, Money};

use crate::fixture::date;

fn m(s: &str) -> Money {
    s.parse().unwrap()
}

struct Fx {
    book: Book,
    chk: AccountId,
    sav: AccountId,
    rent: CategoryId,
}

fn fx() -> Fx {
    let mut book = Book::new(date("2026-06-30")).unwrap();
    let chk = book.account("Checking", AccountType::Checking).unwrap();
    let sav = book.account("Savings", AccountType::Savings).unwrap();
    book.opening_balance(chk, date("2026-01-01"), m("5000.00"))
        .unwrap();
    let rent = book
        .category("Housing:Rent", CategoryKind::Expense)
        .unwrap();
    Fx {
        book,
        chk,
        sav,
        rent,
    }
}

/// Monthly rent of 1000.00 on the 1st from `start`.
fn rent_fields(fx: &Fx, start: &str) -> ScheduleFields {
    let mut rec = Recurrence::new(Frequency::Monthly, date(start));
    rec.day1 = Some(1);
    ScheduleFields {
        account: fx.chk,
        payee: None,
        memo: "rent".into(),
        direction: Direction::Payment,
        amount_type: AmountType::Fixed,
        lines: vec![ScheduleLine {
            target: Target::Category(fx.rent),
            amount: m("-1000.00"),
            memo: String::new(),
            tag: None,
        }],
        recurrence: rec,
        end: End::Never,
        remind_days: 3,
        mode: EntryMode::Remind,
        average_of: None,
    }
}

fn create(fx: &mut Fx, f: &ScheduleFields) -> ScheduleId {
    fx.book.write(|tx| schedule::create(tx, f)).unwrap().id
}

fn create_rent(fx: &mut Fx, start: &str) -> ScheduleId {
    let f = rent_fields(fx, start);
    create(fx, &f)
}

fn get(fx: &Fx, id: ScheduleId) -> kansha_core::schedule::Schedule {
    schedules::get(fx.book.conn(), id).unwrap()
}

fn enter(fx: &mut Fx, id: ScheduleId, due: &str) -> kansha_core::Result<schedule::Entered> {
    fx.book
        .write(|tx| schedule::enter(tx, id, date(due), &EnterEdits::default(), false))
}

/// Create a schedule (REC-100).
///
/// covers: REC-100
#[test]
fn create_sets_first_occurrence_and_audits() {
    let mut fx = fx();
    let id = create_rent(&mut fx, "2026-07-01");
    let s = get(&fx, id);
    assert_eq!(s.next_due, Some(date("2026-07-01")));
    assert_eq!(s.status, ScheduleStatus::Active);
    assert_eq!(s.fields.lines.len(), 1);
    assert_eq!(s.fields.amount().unwrap(), m("-1000.00"));
    let history = audit::history(fx.book.conn(), AuditEntity::Schedule, id.0).unwrap();
    assert_eq!(history.len(), 1);
}

#[test]
fn create_rejects_bad_schedules() {
    let mut fx = fx();
    let ok = rent_fields(&fx, "2026-07-01");

    let mut f = ok.clone();
    f.lines.clear();
    assert!(fx.book.write(|tx| schedule::create(tx, &f)).is_err());

    let mut f = ok.clone();
    f.lines[0].target = Target::Account(fx.chk);
    let e = fx.book.write(|tx| schedule::create(tx, &f)).unwrap_err();
    assert!(e.to_string().contains("different account"), "{e}");

    let mut f = ok.clone();
    f.end = End::OnDate {
        date: date("2026-06-01"),
    };
    assert!(fx.book.write(|tx| schedule::create(tx, &f)).is_err());

    // Ends before the first date the pattern produces.
    let mut f = ok.clone();
    f.recurrence.start_date = date("2026-07-02");
    f.end = End::OnDate {
        date: date("2026-07-20"),
    };
    let e = fx.book.write(|tx| schedule::create(tx, &f)).unwrap_err();
    assert!(e.to_string().contains("no occurrence"), "{e}");

    let mut f = ok.clone();
    f.end = End::AfterCount { count: 0 };
    assert!(fx.book.write(|tx| schedule::create(tx, &f)).is_err());

    let mut f = ok;
    f.recurrence.day1 = None;
    assert!(fx.book.write(|tx| schedule::create(tx, &f)).is_err());
}

#[test]
fn enter_creates_a_linked_transaction_and_advances() {
    let mut fx = fx();
    let id = create_rent(&mut fx, "2026-07-01");
    let e = enter(&mut fx, id, "2026-07-01").unwrap();
    assert_eq!(e.date, date("2026-07-01"));

    let txn = fx.book.txn(e.txn).unwrap();
    assert_eq!(txn.source, TxnSource::Schedule { schedule: id.0 });
    assert_eq!(txn.memo, "rent");
    assert_eq!(fx.book.balance(fx.chk).unwrap(), m("4000.00"));

    let s = get(&fx, id);
    assert_eq!(s.next_due, Some(date("2026-08-01")));
    let occ = schedules::occurrence(fx.book.conn(), id, date("2026-07-01"))
        .unwrap()
        .unwrap();
    assert_eq!(occ.status, OccurrenceStatus::Entered);
    assert_eq!(occ.txn, Some(e.txn));
    assert!(!occ.needs_review);
}

#[test]
fn only_the_next_occurrence_can_be_entered() {
    let mut fx = fx();
    let id = create_rent(&mut fx, "2026-07-01");
    let err = enter(&mut fx, id, "2026-08-01").unwrap_err();
    assert!(err.to_string().contains("next occurrence"), "{err}");
    assert!(enter(&mut fx, id, "2026-07-15").is_err());
    enter(&mut fx, id, "2026-07-01").unwrap();
    // Already handled.
    assert!(enter(&mut fx, id, "2026-07-01").is_err());
}

fn delete_txn(fx: &mut Fx, txn: ledger::TxnId) {
    fx.book.write(|tx| ledger::delete(tx, txn, false)).unwrap();
}

fn occ_status(fx: &Fx, id: ScheduleId, due: &str) -> Option<OccurrenceStatus> {
    schedules::occurrence(fx.book.conn(), id, date(due))
        .unwrap()
        .map(|o| o.status)
}

#[test]
fn entered_transactions_can_be_voided() {
    let mut fx = fx();
    let id = create_rent(&mut fx, "2026-07-01");
    let e = enter(&mut fx, id, "2026-07-01").unwrap();
    fx.book.write(|tx| ledger::void(tx, e.txn, false)).unwrap();
    assert_eq!(
        occ_status(&fx, id, "2026-07-01"),
        Some(OccurrenceStatus::Entered)
    );
}

#[test]
fn deleting_the_latest_entered_transaction_puts_its_occurrence_back_in_due() {
    let mut fx = fx();
    let mut f = rent_fields(&fx, "2026-07-01");
    f.end = End::AfterCount { count: 3 };
    let id = create(&mut fx, &f);
    let e = enter(&mut fx, id, "2026-07-01").unwrap();
    assert_eq!(get(&fx, id).fields.end, End::AfterCount { count: 2 });

    delete_txn(&mut fx, e.txn);
    let s = get(&fx, id);
    assert_eq!(s.next_due, Some(date("2026-07-01")));
    assert_eq!(
        s.fields.end,
        End::AfterCount { count: 3 },
        "# left given back"
    );
    assert_eq!(s.status, ScheduleStatus::Active);
    assert_eq!(occ_status(&fx, id, "2026-07-01"), None);
    assert_eq!(fx.book.balance(fx.chk).unwrap(), m("5000.00"));
    let due = schedule::due_list(fx.book.conn(), date("2026-07-01")).unwrap();
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].nominal, date("2026-07-01"));
    assert!(due[0].actionable);
    // The schedule's change is audited with the delete.
    let hist = audit::history(fx.book.conn(), AuditEntity::Schedule, id.0).unwrap();
    assert!(hist.len() >= 3, "create, enter, revert: {hist:?}");

    // It can be entered again, using up one of "# left" again.
    enter(&mut fx, id, "2026-07-01").unwrap();
    assert_eq!(get(&fx, id).fields.end, End::AfterCount { count: 2 });
    assert_eq!(get(&fx, id).next_due, Some(date("2026-08-01")));
}

#[test]
fn a_reverted_occurrence_keeps_its_one_time_edit_and_drops_its_review_flag() {
    let mut fx = fx();
    let id = create_rent(&mut fx, "2026-07-01");
    fx.book
        .write(|tx| schedule::set_override(tx, id, date("2026-07-01"), None, Some(m("-1100.00"))))
        .unwrap();
    let clock = FixedClock::new(date("2026-07-01"));
    let e = fx
        .book
        .db_mut()
        .write(&clock, Origin::Scheduler, |tx| {
            schedule::enter(tx, id, date("2026-07-01"), &EnterEdits::default(), false)
        })
        .unwrap();
    assert_eq!(schedule::review_list(fx.book.conn()).unwrap().len(), 1);

    delete_txn(&mut fx, e.txn);
    let occ = schedules::occurrence(fx.book.conn(), id, date("2026-07-01"))
        .unwrap()
        .unwrap();
    assert_eq!(occ.status, OccurrenceStatus::Pending);
    assert_eq!(occ.override_amount, Some(m("-1100.00")));
    assert_eq!(occ.txn, None);
    assert!(!occ.needs_review);
    assert!(schedule::review_list(fx.book.conn()).unwrap().is_empty());
    let due = schedule::due_list(fx.book.conn(), date("2026-07-01")).unwrap();
    assert_eq!(due[0].amount, m("-1100.00"));
}

#[test]
fn deleting_the_last_occurrence_of_an_ended_schedule_revives_it() {
    let mut fx = fx();
    let mut f = rent_fields(&fx, "2026-07-01");
    f.recurrence.frequency = Frequency::Once;
    f.recurrence.day1 = None;
    let id = create(&mut fx, &f);
    let e = enter(&mut fx, id, "2026-07-01").unwrap();
    assert_eq!(get(&fx, id).status, ScheduleStatus::Ended);

    delete_txn(&mut fx, e.txn);
    let s = get(&fx, id);
    assert_eq!(s.status, ScheduleStatus::Active);
    assert_eq!(s.next_due, Some(date("2026-07-01")));

    let mut f = rent_fields(&fx, "2026-07-01");
    f.end = End::AfterCount { count: 1 };
    let id = create(&mut fx, &f);
    let e = enter(&mut fx, id, "2026-07-01").unwrap();
    assert_eq!(get(&fx, id).status, ScheduleStatus::Ended);
    delete_txn(&mut fx, e.txn);
    let s = get(&fx, id);
    assert_eq!(s.status, ScheduleStatus::Active);
    assert_eq!(s.fields.end, End::AfterCount { count: 1 });
}

#[test]
fn deleting_an_earlier_entered_transaction_marks_its_occurrence_skipped() {
    // Occurrences are handled in order, so one before a later entered or
    // skipped one cannot become due again: it counts as skipped.
    let mut fx = fx();
    let mut f = rent_fields(&fx, "2026-07-01");
    f.end = End::AfterCount { count: 5 };
    let id = create(&mut fx, &f);
    let july = enter(&mut fx, id, "2026-07-01").unwrap();
    enter(&mut fx, id, "2026-08-01").unwrap();

    delete_txn(&mut fx, july.txn);
    assert_eq!(
        occ_status(&fx, id, "2026-07-01"),
        Some(OccurrenceStatus::Skipped)
    );
    let s = get(&fx, id);
    assert_eq!(s.next_due, Some(date("2026-09-01")));
    assert_eq!(s.fields.end, End::AfterCount { count: 3 });
    assert_eq!(fx.book.balance(fx.chk).unwrap(), m("4000.00"));
}

#[test]
fn deleting_an_auto_entered_transaction_skips_its_occurrence() {
    // Put back in Due, auto-entry would only enter it again.
    let mut fx = fx();
    let mut f = rent_fields(&fx, "2026-07-01");
    f.mode = EntryMode::Auto;
    let id = create(&mut fx, &f);
    let clock = FixedClock::new(date("2026-07-02"));
    let report = schedule::auto_enter_due(fx.book.db_mut(), &clock).unwrap();
    delete_txn(&mut fx, report.entered[0].txn);
    assert_eq!(
        occ_status(&fx, id, "2026-07-01"),
        Some(OccurrenceStatus::Skipped)
    );
    assert_eq!(get(&fx, id).next_due, Some(date("2026-08-01")));
    let again = schedule::auto_enter_due(fx.book.db_mut(), &clock).unwrap();
    assert!(again.entered.is_empty());
}

#[test]
fn deleting_a_transaction_of_a_deleted_schedule_keeps_the_schedule_deleted() {
    let mut fx = fx();
    let id = create_rent(&mut fx, "2026-07-01");
    let e = enter(&mut fx, id, "2026-07-01").unwrap();
    fx.book.write(|tx| schedule::delete(tx, id)).unwrap();
    delete_txn(&mut fx, e.txn);
    assert_eq!(get(&fx, id).status, ScheduleStatus::Deleted);
    assert_eq!(
        occ_status(&fx, id, "2026-07-01"),
        Some(OccurrenceStatus::Skipped)
    );
}

#[test]
fn deleting_a_transaction_the_edited_series_left_behind_skips_its_occurrence() {
    let mut fx = fx();
    let mut f = rent_fields(&fx, "2026-07-01");
    f.end = End::AfterCount { count: 3 };
    let id = create(&mut fx, &f);
    let e = enter(&mut fx, id, "2026-07-01").unwrap();
    // The series moves to the 15th; July 1 is no longer one of its dates.
    f.recurrence.day1 = Some(15);
    f.end = End::AfterCount { count: 2 };
    fx.book.write(|tx| schedule::update(tx, id, &f)).unwrap();
    assert_eq!(get(&fx, id).next_due, Some(date("2026-07-15")));

    delete_txn(&mut fx, e.txn);
    let s = get(&fx, id);
    assert_eq!(s.next_due, Some(date("2026-07-15")));
    assert_eq!(s.fields.end, End::AfterCount { count: 2 });
    assert_eq!(
        occ_status(&fx, id, "2026-07-01"),
        Some(OccurrenceStatus::Skipped)
    );
    let due = schedule::due_list(fx.book.conn(), date("2026-07-15")).unwrap();
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].nominal, date("2026-07-15"));
    assert!(due[0].actionable);
    enter(&mut fx, id, "2026-07-15").unwrap();
}

#[test]
fn a_date_outside_the_series_is_refused_without_walking_the_whole_series() {
    let mut fx = fx();
    let id = create_rent(&mut fx, "2026-07-01");
    let started = std::time::Instant::now();
    let r = fx.book.write(|tx| {
        schedule::set_override(tx, id, date("2026-07-02"), Some(date("2026-07-03")), None)
    });
    assert!(matches!(r, Err(Error::Invalid(_))), "{r:?}");
    assert!(
        started.elapsed() < std::time::Duration::from_millis(500),
        "took {:?}",
        started.elapsed()
    );
}

#[test]
fn skip_uses_up_an_occurrence_without_a_transaction() {
    let mut fx = fx();
    let mut f = rent_fields(&fx, "2026-07-01");
    f.end = End::AfterCount { count: 3 };
    let id = create(&mut fx, &f);
    fx.book
        .write(|tx| schedule::skip(tx, id, date("2026-07-01")))
        .unwrap();
    let s = get(&fx, id);
    assert_eq!(s.next_due, Some(date("2026-08-01")));
    assert_eq!(s.fields.end, End::AfterCount { count: 2 });
    assert_eq!(fx.book.balance(fx.chk).unwrap(), m("5000.00"));
    let occ = schedules::occurrence(fx.book.conn(), id, date("2026-07-01"))
        .unwrap()
        .unwrap();
    assert_eq!(occ.status, OccurrenceStatus::Skipped);
    assert_eq!(occ.txn, None);
}

#[test]
fn number_left_counts_down_and_the_schedule_ends() {
    let mut fx = fx();
    let mut f = rent_fields(&fx, "2026-07-01");
    f.end = End::AfterCount { count: 2 };
    let id = create(&mut fx, &f);
    enter(&mut fx, id, "2026-07-01").unwrap();
    assert_eq!(get(&fx, id).fields.end, End::AfterCount { count: 1 });
    enter(&mut fx, id, "2026-08-01").unwrap();
    let s = get(&fx, id);
    assert_eq!(s.status, ScheduleStatus::Ended);
    assert_eq!(s.next_due, None);
    assert_eq!(s.fields.end, End::AfterCount { count: 0 });
    assert!(enter(&mut fx, id, "2026-09-01").is_err());
    assert!(
        schedule::due_list(fx.book.conn(), date("2027-01-01"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn end_date_stops_the_series() {
    let mut fx = fx();
    let mut f = rent_fields(&fx, "2026-07-01");
    f.end = End::OnDate {
        date: date("2026-08-15"),
    };
    let id = create(&mut fx, &f);
    enter(&mut fx, id, "2026-07-01").unwrap();
    enter(&mut fx, id, "2026-08-01").unwrap();
    assert_eq!(get(&fx, id).status, ScheduleStatus::Ended);
}

#[test]
fn once_ends_after_one_occurrence() {
    let mut fx = fx();
    let mut f = rent_fields(&fx, "2026-07-04");
    f.recurrence = Recurrence::new(Frequency::Once, date("2026-07-04"));
    let id = create(&mut fx, &f);
    enter(&mut fx, id, "2026-07-04").unwrap();
    assert_eq!(get(&fx, id).status, ScheduleStatus::Ended);
}

#[test]
fn estimated_amount_needs_confirmation_or_an_amount() {
    let mut fx = fx();
    let mut f = rent_fields(&fx, "2026-07-01");
    f.amount_type = AmountType::Estimated;
    let id = create(&mut fx, &f);
    let err = enter(&mut fx, id, "2026-07-01").unwrap_err();
    assert!(matches!(err, Error::ConfirmationRequired(_)), "{err}");
    assert_eq!(fx.book.balance(fx.chk).unwrap(), m("5000.00"));

    // An actual amount is the confirmation.
    let edits = EnterEdits {
        entry: None,
        date: None,
        amount: Some(m("-1012.34")),
    };
    fx.book
        .write(|tx| schedule::enter(tx, id, date("2026-07-01"), &edits, false))
        .unwrap();
    assert_eq!(fx.book.balance(fx.chk).unwrap(), m("3987.66"));

    // Or confirming the estimate as it stands.
    fx.book
        .write(|tx| schedule::enter(tx, id, date("2026-08-01"), &EnterEdits::default(), true))
        .unwrap();
    assert_eq!(fx.book.balance(fx.chk).unwrap(), m("2987.66"));
}

#[test]
fn enter_with_edited_date_and_amount() {
    let mut fx = fx();
    let id = create_rent(&mut fx, "2026-07-01");
    let edits = EnterEdits {
        entry: None,
        date: Some(date("2026-07-03")),
        amount: Some(m("-950.00")),
    };
    let e = fx
        .book
        .write(|tx| schedule::enter(tx, id, date("2026-07-01"), &edits, false))
        .unwrap();
    assert_eq!(e.date, date("2026-07-03"));
    let txn = fx.book.txn(e.txn).unwrap();
    assert_eq!(txn.date, date("2026-07-03"));
    assert_eq!(fx.book.balance(fx.chk).unwrap(), m("4050.00"));
    // The series itself is unchanged.
    assert_eq!(get(&fx, id).fields.amount().unwrap(), m("-1000.00"));
    assert_eq!(get(&fx, id).next_due, Some(date("2026-08-01")));
}

#[test]
fn one_time_override_applies_to_that_occurrence_only() {
    let mut fx = fx();
    let id = create_rent(&mut fx, "2026-07-01");
    let occ = fx
        .book
        .write(|tx| {
            schedule::set_override(
                tx,
                id,
                date("2026-07-01"),
                Some(date("2026-07-05")),
                Some(m("-1100.00")),
            )
        })
        .unwrap()
        .unwrap();
    assert_eq!(occ.status, OccurrenceStatus::Pending);

    let due = schedule::due_list(fx.book.conn(), date("2026-07-06")).unwrap();
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].date, date("2026-07-05"));
    assert_eq!(due[0].amount, m("-1100.00"));
    assert!(due[0].overridden);

    let e = enter(&mut fx, id, "2026-07-01").unwrap();
    assert_eq!(e.date, date("2026-07-05"));
    assert_eq!(fx.book.balance(fx.chk).unwrap(), m("3900.00"));

    // August is unaffected.
    let next = schedule::due_list(fx.book.conn(), date("2026-08-01")).unwrap();
    assert_eq!(next[0].amount, m("-1000.00"));
    assert!(!next[0].overridden);
}

#[test]
fn override_can_be_cleared_and_must_name_an_upcoming_occurrence() {
    let mut fx = fx();
    let id = create_rent(&mut fx, "2026-07-01");
    fx.book
        .write(|tx| schedule::set_override(tx, id, date("2026-08-01"), None, Some(m("-1.00"))))
        .unwrap();
    assert_eq!(
        schedules::pending_occurrences(fx.book.conn(), id)
            .unwrap()
            .len(),
        1
    );
    let gone = fx
        .book
        .write(|tx| schedule::set_override(tx, id, date("2026-08-01"), None, None))
        .unwrap();
    assert!(gone.is_none());
    assert!(
        schedules::pending_occurrences(fx.book.conn(), id)
            .unwrap()
            .is_empty()
    );

    let err = fx
        .book
        .write(|tx| schedule::set_override(tx, id, date("2026-07-15"), None, Some(m("-1.00"))))
        .unwrap_err();
    assert!(err.to_string().contains("not an upcoming"), "{err}");
}

#[test]
fn a_later_occurrence_can_have_an_override_that_lands_in_the_due_list() {
    let mut fx = fx();
    let id = create_rent(&mut fx, "2026-07-01");
    // Move September's payment up to July 2.
    fx.book
        .write(|tx| {
            schedule::set_override(tx, id, date("2026-09-01"), Some(date("2026-07-02")), None)
        })
        .unwrap();
    let due = schedule::due_list(fx.book.conn(), date("2026-07-02")).unwrap();
    let nominals: Vec<String> = due.iter().map(|v| v.nominal.to_string()).collect();
    assert_eq!(nominals, ["2026-07-01", "2026-09-01"]);
    assert!(!due[1].actionable);
    assert!(due[0].actionable);
}

/// Edit a schedule (REC-100).
///
/// covers: REC-100
#[test]
fn series_edit_keeps_history_and_drops_overrides() {
    let mut fx = fx();
    let id = create_rent(&mut fx, "2026-07-01");
    enter(&mut fx, id, "2026-07-01").unwrap();
    fx.book
        .write(|tx| schedule::set_override(tx, id, date("2026-08-01"), None, Some(m("-1.00"))))
        .unwrap();

    let mut f = get(&fx, id).fields;
    f.lines[0].amount = m("-1050.00");
    f.recurrence.start_date = date("2026-07-01");
    let s = fx.book.write(|tx| schedule::update(tx, id, &f)).unwrap();
    // July is already entered; the series continues with August.
    assert_eq!(s.next_due, Some(date("2026-08-01")));
    assert_eq!(s.fields.amount().unwrap(), m("-1050.00"));
    assert!(
        schedules::pending_occurrences(fx.book.conn(), id)
            .unwrap()
            .is_empty()
    );
    // The entered July transaction is untouched.
    assert_eq!(fx.book.balance(fx.chk).unwrap(), m("4000.00"));

    let e = enter(&mut fx, id, "2026-08-01").unwrap();
    assert_eq!(
        fx.book.txn(e.txn).unwrap().postings[0].amount,
        m("-1050.00")
    );
    let history = audit::history(fx.book.conn(), AuditEntity::Schedule, id.0).unwrap();
    assert!(history.len() >= 4);
}

#[test]
fn series_edit_can_move_the_next_date_and_revive_an_ended_schedule() {
    let mut fx = fx();
    let mut f = rent_fields(&fx, "2026-07-01");
    f.end = End::AfterCount { count: 1 };
    let id = create(&mut fx, &f);
    enter(&mut fx, id, "2026-07-01").unwrap();
    assert_eq!(get(&fx, id).status, ScheduleStatus::Ended);

    let mut g = get(&fx, id).fields;
    g.end = End::AfterCount { count: 2 };
    let s = fx.book.write(|tx| schedule::update(tx, id, &g)).unwrap();
    assert_eq!(s.status, ScheduleStatus::Active);
    assert_eq!(s.next_due, Some(date("2026-08-01")));

    // Move the start forward.
    let mut h = s.fields.clone();
    h.recurrence.start_date = date("2026-09-15");
    let s = fx.book.write(|tx| schedule::update(tx, id, &h)).unwrap();
    assert_eq!(s.next_due, Some(date("2026-10-01")));
}

/// Delete a schedule (REC-100).
///
/// covers: REC-100
#[test]
fn delete_removes_an_unused_schedule_and_keeps_a_used_one() {
    let mut fx = fx();
    let unused = create_rent(&mut fx, "2026-07-01");
    fx.book.write(|tx| schedule::delete(tx, unused)).unwrap();
    assert!(schedules::get(fx.book.conn(), unused).is_err());

    let used = create_rent(&mut fx, "2026-07-01");
    let e = enter(&mut fx, used, "2026-07-01").unwrap();
    fx.book.write(|tx| schedule::delete(tx, used)).unwrap();
    assert_eq!(get(&fx, used).status, ScheduleStatus::Deleted);
    assert!(schedule::list_rows(fx.book.conn()).unwrap().is_empty());
    assert!(
        schedule::due_list(fx.book.conn(), date("2030-01-01"))
            .unwrap()
            .is_empty()
    );
    // The entered transaction keeps its link.
    assert_eq!(
        fx.book.txn(e.txn).unwrap().source,
        TxnSource::Schedule { schedule: used.0 }
    );
    assert!(fx.book.write(|tx| schedule::delete(tx, used)).is_err());
    let again = rent_fields(&fx, "2026-07-01");
    assert!(
        fx.book
            .write(|tx| schedule::update(tx, used, &again))
            .is_err()
    );
}

#[test]
fn due_list_honors_remind_days_and_reports_overdue() {
    let mut fx = fx();
    let mut f = rent_fields(&fx, "2026-07-01");
    f.remind_days = 5;
    let id = create(&mut fx, &f);

    // June 25: July 1 is 6 days out: not yet.
    assert!(
        schedule::due_list(fx.book.conn(), date("2026-06-25"))
            .unwrap()
            .is_empty()
    );
    // June 26: within 5 days.
    let due = schedule::due_list(fx.book.conn(), date("2026-06-26")).unwrap();
    assert_eq!(due.len(), 1);
    assert!(!due[0].overdue);
    assert_eq!(due[0].schedule, id);

    // Two months later, July and August are overdue, September is due soon.
    let due = schedule::due_list(fx.book.conn(), date("2026-08-29")).unwrap();
    let dates: Vec<(String, bool)> = due
        .iter()
        .map(|v| (v.date.to_string(), v.overdue))
        .collect();
    assert_eq!(
        dates,
        [
            ("2026-07-01".to_string(), true),
            ("2026-08-01".to_string(), true),
            ("2026-09-01".to_string(), false),
        ]
    );
    // Only the earliest can be entered now.
    assert_eq!(
        due.iter().map(|v| v.actionable).collect::<Vec<_>>(),
        [true, false, false]
    );
}

#[test]
fn weekend_rule_moves_the_due_date_and_entered_date() {
    let mut fx = fx();
    // 2026-08-01 is a Saturday.
    let mut f = rent_fields(&fx, "2026-08-01");
    f.recurrence.weekend_rule = WeekendRule::Previous;
    let id = create(&mut fx, &f);
    let due = schedule::due_list(fx.book.conn(), date("2026-08-01")).unwrap();
    assert_eq!(due[0].nominal, date("2026-08-01"));
    assert_eq!(due[0].date, date("2026-07-31"));
    let e = enter(&mut fx, id, "2026-08-01").unwrap();
    assert_eq!(e.date, date("2026-07-31"));
    // The nominal date, not the shifted one, identifies the occurrence.
    assert_eq!(get(&fx, id).next_due, Some(date("2026-09-01")));
    let rows = schedule::list_rows(fx.book.conn()).unwrap();
    assert_eq!(rows[0].due_date, Some(date("2026-09-01")));
}

#[test]
fn transfers_and_splits_enter_correctly() {
    let mut fx = fx();
    let mut f = rent_fields(&fx, "2026-07-01");
    f.lines = vec![
        ScheduleLine {
            target: Target::Category(fx.rent),
            amount: m("-800.00"),
            memo: "rent".into(),
            tag: None,
        },
        ScheduleLine {
            target: Target::Account(fx.sav),
            amount: m("-200.00"),
            memo: "save".into(),
            tag: None,
        },
    ];
    let id = create(&mut fx, &f);
    assert_eq!(get(&fx, id).fields.amount().unwrap(), m("-1000.00"));

    // A split's amount can't be edited at entry.
    let edits = EnterEdits {
        entry: None,
        date: None,
        amount: Some(m("-900.00")),
    };
    assert!(
        fx.book
            .write(|tx| schedule::enter(tx, id, date("2026-07-01"), &edits, false))
            .is_err()
    );

    enter(&mut fx, id, "2026-07-01").unwrap();
    assert_eq!(fx.book.balance(fx.chk).unwrap(), m("4000.00"));
    assert_eq!(fx.book.balance(fx.sav).unwrap(), m("200.00"));
}

#[test]
fn a_single_tag_becomes_the_entry_tag() {
    let mut fx = fx();
    let trip = fx.book.tag("Trip").unwrap();
    let mut f = rent_fields(&fx, "2026-07-01");
    f.lines[0].tag = Some(trip);
    let id = create(&mut fx, &f);
    let e = enter(&mut fx, id, "2026-07-01").unwrap();
    let txn = fx.book.txn(e.txn).unwrap();
    assert_eq!(txn.posting_for(fx.chk).unwrap().tags, vec![trip]);
}

/// Close an account with its schedule left active, as before 0.7.210,
/// when closing did not end schedules.
fn close_behind_its_back(fx: &mut Fx, account: AccountId) {
    fx.book
        .write(|tx| kansha_core::persistence::accounts::close(tx, account, date("2026-06-30")))
        .unwrap();
}

/// ACCT-210: closing names the active schedules that use the account, and
/// ends them once agreed; without that it is refused. A schedule refuses
/// a closed account (FA-53).
#[test]
fn closing_an_account_ends_the_schedules_that_use_it() {
    let mut fx = fx();
    let sav = fx.sav;
    let mut own = rent_fields(&fx, "2026-07-01");
    own.account = sav;
    let own = create(&mut fx, &own);
    // As the other side of a transfer, with a payee.
    let payee = fx.book.payee("To savings").unwrap();
    let mut to = rent_fields(&fx, "2026-07-05");
    to.payee = Some(payee);
    to.lines[0].target = Target::Account(sav);
    to.end = End::AfterCount { count: 5 };
    let transfer = create(&mut fx, &to);
    let other = create_rent(&mut fx, "2026-07-01");

    let close = |fx: &mut Fx, yes| {
        fx.book
            .write(|tx| ledger::close_account(tx, sav, date("2026-06-30"), yes))
    };
    let e = close(&mut fx, false).unwrap_err();
    let Error::ConfirmationRequired(ask) = &e else {
        panic!("{e:?}")
    };
    assert!(
        ask.contains("rent, monthly") && ask.contains("To savings"),
        "{ask}"
    );
    assert_eq!(get(&fx, own).status, ScheduleStatus::Active);

    close(&mut fx, true).unwrap();
    for id in [own, transfer] {
        let s = get(&fx, id);
        assert_eq!((s.status, s.next_due), (ScheduleStatus::Ended, None));
    }
    assert_eq!(get(&fx, other).status, ScheduleStatus::Active);
    let due = schedule::due_list(fx.book.conn(), date("2026-08-01")).unwrap();
    assert!(due.iter().all(|v| v.schedule == other));

    for (id, f) in [
        (transfer, &to),
        (own, &{
            let mut f = to.clone();
            f.account = sav;
            f.lines[0].target = Target::Category(fx.rent);
            f
        }),
    ] {
        let e = fx.book.write(|tx| schedule::create(tx, f)).unwrap_err();
        assert!(e.to_string().contains("is closed"), "{e}");
        assert!(fx.book.write(|tx| schedule::update(tx, id, f)).is_err());
    }
}

#[test]
fn entering_into_a_closed_account_fails_and_changes_nothing() {
    let mut fx = fx();
    let sav = fx.sav;
    let mut f = rent_fields(&fx, "2026-07-01");
    f.account = sav;
    let id = create(&mut fx, &f);
    close_behind_its_back(&mut fx, sav);
    assert!(enter(&mut fx, id, "2026-07-01").is_err());
    assert_eq!(get(&fx, id).next_due, Some(date("2026-07-01")));
    assert!(
        schedules::occurrence(fx.book.conn(), id, date("2026-07-01"))
            .unwrap()
            .is_none()
    );
}

#[test]
fn auto_enter_enters_missed_occurrences_and_flags_them() {
    let mut fx = fx();
    let mut f = rent_fields(&fx, "2026-07-01");
    f.mode = EntryMode::Auto;
    let id = create(&mut fx, &f);
    // A remind schedule and an estimated auto schedule are left alone.
    let remind = create_rent(&mut fx, "2026-07-01");
    let mut est = rent_fields(&fx, "2026-07-01");
    est.mode = EntryMode::Auto;
    est.amount_type = AmountType::Estimated;
    let est = create(&mut fx, &est);

    // The app was closed until Sept 15: July, Aug, Sept are due.
    let clock = FixedClock::new(date("2026-09-15"));
    let report = schedule::auto_enter_due(fx.book.db_mut(), &clock).unwrap();
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    let dates: Vec<String> = report.entered.iter().map(|e| e.date.to_string()).collect();
    assert_eq!(dates, ["2026-07-01", "2026-08-01", "2026-09-01"]);
    assert_eq!(fx.book.balance(fx.chk).unwrap(), m("2000.00"));
    assert_eq!(get(&fx, id).next_due, Some(date("2026-10-01")));
    assert_eq!(get(&fx, remind).next_due, Some(date("2026-07-01")));
    assert_eq!(get(&fx, est).next_due, Some(date("2026-07-01")));

    // Flagged for review, and the audit origin says scheduler.
    let review = schedule::review_list(fx.book.conn()).unwrap();
    assert_eq!(review.len(), 3);
    assert!(review.iter().all(|v| v.needs_review && v.txn.is_some()));
    let txn_history =
        audit::history(fx.book.conn(), AuditEntity::Txn, review[0].txn.unwrap().0).unwrap();
    assert_eq!(txn_history[0].origin, "scheduler");

    // Running it again does nothing.
    let again = schedule::auto_enter_due(fx.book.db_mut(), &clock).unwrap();
    assert!(again.entered.is_empty());

    // Dismiss one; two remain.
    let first = &review[0];
    let dismissed = fx
        .book
        .write(|tx| schedule::dismiss_review(tx, &[(first.schedule, first.nominal)]))
        .unwrap();
    assert_eq!(dismissed, 1);
    assert_eq!(schedule::review_list(fx.book.conn()).unwrap().len(), 2);
}

#[test]
fn auto_enter_reports_a_failure_and_carries_on() {
    let mut fx = fx();
    let sav = fx.sav;
    let mut bad = rent_fields(&fx, "2026-07-01");
    bad.account = sav;
    bad.mode = EntryMode::Auto;
    let bad_id = create(&mut fx, &bad);
    let mut good = rent_fields(&fx, "2026-07-01");
    good.mode = EntryMode::Auto;
    let good_id = create(&mut fx, &good);
    close_behind_its_back(&mut fx, sav);

    let clock = FixedClock::new(date("2026-07-02"));
    let report = schedule::auto_enter_due(fx.book.db_mut(), &clock).unwrap();
    assert_eq!(report.entered.len(), 1);
    assert_eq!(report.entered[0].schedule, good_id);
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.failed[0].schedule, bad_id);
    // The failed one is still due.
    let due = schedule::due_list(fx.book.conn(), date("2026-07-02")).unwrap();
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].schedule, bad_id);
}

#[test]
fn ledger_create_still_refuses_the_scheduler_origin() {
    let mut fx = fx();
    let entry = fx
        .book
        .entry(fx.chk, date("2026-07-01"))
        .amount(m("-1.00"))
        .category(fx.rent)
        .build()
        .unwrap();
    let clock = FixedClock::new(date("2026-07-01"));
    let err = fx
        .book
        .db_mut()
        .write(&clock, Origin::Scheduler, |tx| {
            ledger::create_entry(tx, &entry)
        })
        .unwrap_err();
    assert!(err.to_string().contains("through their schedule"), "{err}");
}

/// The Scheduled Transactions list's columns and order (REC-300).
///
/// covers: REC-300
#[test]
fn list_rows_describe_and_order_schedules() {
    let mut fx = fx();
    let mut a = rent_fields(&fx, "2026-08-01");
    a.end = End::AfterCount { count: 12 };
    create(&mut fx, &a);
    let b = create_rent(&mut fx, "2026-07-01");
    let rows = schedule::list_rows(fx.book.conn()).unwrap();
    assert_eq!(rows[0].schedule.id, b);
    assert_eq!(rows[0].how_often, "Monthly on the 1st");
    assert_eq!(rows[0].left, None);
    assert_eq!(rows[1].left, Some(12));
    assert_eq!(rows[1].amount, m("-1000.00"));
}

#[test]
fn calendar_lists_pending_and_done_occurrences_with_account_filter() {
    let mut fx = fx();
    let id = create_rent(&mut fx, "2026-07-01");
    let mut sv = rent_fields(&fx, "2026-07-10");
    sv.account = fx.sav;
    sv.recurrence.day1 = Some(10);
    let sav_id = create(&mut fx, &sv);
    let today = date("2026-06-30");

    let all = schedule::occurrences_between(
        fx.book.conn(),
        date("2026-07-01"),
        date("2026-08-31"),
        today,
        None,
        false,
    )
    .unwrap();
    let got: Vec<(String, ScheduleId)> = all
        .iter()
        .map(|v| (v.date.to_string(), v.schedule))
        .collect();
    assert_eq!(
        got,
        [
            ("2026-07-01".to_string(), id),
            ("2026-07-10".to_string(), sav_id),
            ("2026-08-01".to_string(), id),
            ("2026-08-10".to_string(), sav_id),
        ]
    );

    let only_chk = schedule::occurrences_between(
        fx.book.conn(),
        date("2026-07-01"),
        date("2026-08-31"),
        today,
        Some(&[fx.chk]),
        false,
    )
    .unwrap();
    assert_eq!(only_chk.len(), 2);

    // Enter July; it moves from pending to done.
    enter(&mut fx, id, "2026-07-01").unwrap();
    let pending = schedule::occurrences_between(
        fx.book.conn(),
        date("2026-07-01"),
        date("2026-07-31"),
        today,
        Some(&[fx.chk]),
        false,
    )
    .unwrap();
    assert!(pending.is_empty());
    let with_done = schedule::occurrences_between(
        fx.book.conn(),
        date("2026-07-01"),
        date("2026-07-31"),
        today,
        Some(&[fx.chk]),
        true,
    )
    .unwrap();
    assert_eq!(with_done.len(), 1);
    assert_eq!(with_done[0].status, OccurrenceStatus::Entered);
    assert_eq!(with_done[0].amount, m("-1000.00"));
}

#[test]
fn projected_balance_adds_pending_occurrences() {
    let mut fx = fx();
    create_rent(&mut fx, "2026-07-01");
    // A payday transfer from savings on the 15th.
    let mut sv = rent_fields(&fx, "2026-07-15");
    sv.account = fx.sav;
    sv.recurrence.day1 = Some(15);
    sv.lines = vec![ScheduleLine {
        target: Target::Account(fx.chk),
        amount: m("-300.00"),
        memo: String::new(),
        tag: None,
    }];
    create(&mut fx, &sv);

    let days = schedule::projected_balances(
        fx.book.conn(),
        fx.chk,
        date("2026-06-30"),
        date("2026-08-01"),
        date("2026-06-30"),
    )
    .unwrap();
    let at = |d: &str| {
        days.iter()
            .find(|x| x.date == date(d))
            .unwrap()
            .balance
            .to_string()
    };
    assert_eq!(at("2026-06-30"), "5000.00");
    assert_eq!(at("2026-07-01"), "4000.00");
    assert_eq!(at("2026-07-14"), "4000.00");
    // The transfer from savings is +300 to checking.
    assert_eq!(at("2026-07-15"), "4300.00");
    assert_eq!(at("2026-08-01"), "3300.00");
    assert_eq!(days.len(), 33);
}

#[test]
fn projection_counts_overdue_items_today_and_real_future_entries_on_their_dates() {
    let mut fx = fx();
    // Overdue: rent was due June 1, never entered.
    let mut f = rent_fields(&fx, "2026-06-01");
    f.end = End::AfterCount { count: 1 };
    create(&mut fx, &f);
    // A real future-dated entry.
    fx.book
        .entry(fx.chk, date("2026-07-10"))
        .amount(m("-50.00"))
        .category(fx.rent)
        .save()
        .unwrap();
    let days = schedule::projected_balances(
        fx.book.conn(),
        fx.chk,
        date("2026-06-29"),
        date("2026-07-10"),
        date("2026-06-30"),
    )
    .unwrap();
    let at = |d: &str| {
        days.iter()
            .find(|x| x.date == date(d))
            .unwrap()
            .balance
            .to_string()
    };
    assert_eq!(at("2026-06-29"), "5000.00");
    assert_eq!(at("2026-06-30"), "4000.00");
    assert_eq!(at("2026-07-09"), "4000.00");
    assert_eq!(at("2026-07-10"), "3950.00");

    // A window that starts later folds earlier items into the opening.
    let later = schedule::projected_balances(
        fx.book.conn(),
        fx.chk,
        date("2026-07-05"),
        date("2026-07-05"),
        date("2026-06-30"),
    )
    .unwrap();
    assert_eq!(later[0].balance.to_string(), "4000.00");
}

/// "Schedule this" from an existing transaction (REC-140).
///
/// covers: REC-140
#[test]
fn from_entry_prefills_a_monthly_schedule() {
    let mut fx = fx();
    let txn = fx
        .book
        .entry(fx.chk, date("2026-06-15"))
        .payee("Landlord")
        .amount(m("-900.00"))
        .memo("rent")
        .category(fx.rent)
        .save()
        .unwrap();
    let entry = ledger::Entry::from_txn(&txn, fx.chk).unwrap();
    let f = schedule::from_entry(&entry).unwrap();
    assert_eq!(f.recurrence.frequency, Frequency::Monthly);
    assert_eq!(f.recurrence.day1, Some(15));
    assert_eq!(f.recurrence.start_date, date("2026-07-15"));
    assert_eq!(f.amount().unwrap(), m("-900.00"));
    assert_eq!(f.payee, entry.payee);
    let id = create(&mut fx, &f);
    assert_eq!(get(&fx, id).next_due, Some(date("2026-07-15")));
}

#[test]
fn prefill_gives_the_entry_with_one_time_edits_applied() {
    let mut fx = fx();
    let id = create_rent(&mut fx, "2026-07-01");
    fx.book
        .write(|tx| {
            schedule::set_override(
                tx,
                id,
                date("2026-07-01"),
                Some(date("2026-07-05")),
                Some(m("-1100.00")),
            )
        })
        .unwrap();
    let e = schedule::prefill_entry(fx.book.conn(), id, date("2026-07-01")).unwrap();
    assert_eq!(e.account, fx.chk);
    assert_eq!(e.date, date("2026-07-05"));
    assert_eq!(e.amount, m("-1100.00"));
    assert_eq!(e.memo, "rent");
    assert_eq!(e.lines.len(), 1);
    assert!(schedule::prefill_entry(fx.book.conn(), id, date("2026-08-01")).is_err());
}

#[test]
fn enter_with_an_edited_entry_uses_it_whole() {
    let mut fx = fx();
    let mut f = rent_fields(&fx, "2026-07-01");
    f.amount_type = AmountType::Estimated;
    let id = create(&mut fx, &f);
    let groceries = fx.book.category("Food", CategoryKind::Expense).unwrap();
    let mut entry = schedule::prefill_entry(fx.book.conn(), id, date("2026-07-01")).unwrap();
    entry.amount = m("-60.00");
    entry.memo = "changed".into();
    entry.date = date("2026-07-02");
    entry.lines = vec![ledger::EntryLine::new(
        Target::Category(groceries),
        m("-60.00"),
    )];
    let edits = EnterEdits {
        entry: Some(entry.clone()),
        ..EnterEdits::default()
    };
    // No confirmation needed: the entry states the amount.
    let e = fx
        .book
        .write(|tx| schedule::enter(tx, id, date("2026-07-01"), &edits, false))
        .unwrap();
    let txn = fx.book.txn(e.txn).unwrap();
    assert_eq!(txn.memo, "changed");
    assert_eq!(txn.date, date("2026-07-02"));
    assert_eq!(txn.source, TxnSource::Schedule { schedule: id.0 });
    assert_eq!(fx.book.balance(fx.chk).unwrap(), m("4940.00"));
    assert_eq!(get(&fx, id).next_due, Some(date("2026-08-01")));

    // Wrong account is refused.
    let mut wrong = entry;
    wrong.account = fx.sav;
    let edits = EnterEdits {
        entry: Some(wrong),
        ..EnterEdits::default()
    };
    assert!(
        fx.book
            .write(|tx| schedule::enter(tx, id, date("2026-08-01"), &edits, false))
            .is_err()
    );
}

#[test]
fn calendar_lists_register_transactions_but_not_investments_voids_or_scheduled_ones() {
    let mut fx = fx();
    let ira = fx.book.account("IRA", AccountType::TraditionalIra).unwrap();
    let food = fx.book.category("Food", CategoryKind::Expense).unwrap();
    let groceries = fx
        .book
        .entry(fx.chk, date("2026-07-03"))
        .amount(m("-45.00"))
        .payee("Costco")
        .category(food)
        .save()
        .unwrap();
    let transfer = fx
        .book
        .entry(fx.chk, date("2026-07-04"))
        .amount(m("-200.00"))
        .transfer(fx.sav)
        .save()
        .unwrap();
    let voided = fx
        .book
        .entry(fx.chk, date("2026-07-05"))
        .amount(m("-10.00"))
        .category(food)
        .save()
        .unwrap();
    fx.book
        .write(|tx| ledger::void(tx, voided.id, false))
        .unwrap();
    // Cash put into the IRA from Checking: shows in Checking only.
    let mut cash = InvInput::new(ira, InvAction::CashIn, date("2026-07-06"));
    cash.amount = Some(m("300.00"));
    cash.counterpart = Some(Target::Account(fx.chk));
    fx.book.invest(&cash).unwrap();
    // A scheduled transfer to Savings: its Checking side is the entered
    // occurrence; its Savings side is a register transaction.
    let mut f = rent_fields(&fx, "2026-07-01");
    f.lines[0].target = Target::Account(fx.sav);
    let id = create(&mut fx, &f);
    let e = enter(&mut fx, id, "2026-07-01").unwrap();
    // Outside the range.
    fx.book
        .entry(fx.chk, date("2026-08-01"))
        .amount(m("-1.00"))
        .category(food)
        .save()
        .unwrap();

    let from = date("2026-07-01");
    let to = date("2026-07-31");
    let all = schedule::register_between(fx.book.conn(), from, to, None).unwrap();
    let got: Vec<(String, i64, AccountId, Money)> = all
        .iter()
        .map(|t| (t.date.to_string(), t.txn.0, t.account, t.amount))
        .collect();
    assert_eq!(
        got,
        [
            ("2026-07-01".to_string(), e.txn.0, fx.sav, m("1000.00")),
            (
                "2026-07-03".to_string(),
                groceries.id.0,
                fx.chk,
                m("-45.00")
            ),
            (
                "2026-07-04".to_string(),
                transfer.id.0,
                fx.chk,
                m("-200.00")
            ),
            ("2026-07-04".to_string(), transfer.id.0, fx.sav, m("200.00")),
            ("2026-07-06".to_string(), all[4].txn.0, fx.chk, m("-300.00")),
        ]
    );
    assert_eq!(all[1].payee, Some(fx.book.payee("Costco").unwrap()));

    let sav_only = schedule::register_between(fx.book.conn(), from, to, Some(&[fx.sav])).unwrap();
    assert_eq!(sav_only.len(), 2);
    assert!(sav_only.iter().all(|t| t.account == fx.sav));
    let ira_only = schedule::register_between(fx.book.conn(), from, to, Some(&[ira])).unwrap();
    assert!(ira_only.is_empty());
}

/// A one-line schedule from `account`: monthly on the 1st from 2026-07-01.
fn one_line(account: AccountId, target: Target, amount: &str) -> ScheduleFields {
    let mut rec = Recurrence::new(Frequency::Monthly, date("2026-07-01"));
    rec.day1 = Some(1);
    ScheduleFields {
        account,
        payee: None,
        memo: "move".into(),
        direction: Direction::of(m(amount)),
        amount_type: AmountType::Fixed,
        lines: vec![ScheduleLine {
            target,
            amount: m(amount),
            memo: String::new(),
            tag: None,
        }],
        recurrence: rec,
        end: End::Never,
        remind_days: 3,
        mode: EntryMode::Remind,
        average_of: None,
    }
}

/// A schedule on an investment account (REC-115).
///
/// covers: REC-115
#[test]
fn a_schedule_on_an_investment_account_enters_as_cash_out() {
    let mut fx = fx();
    let (chk, sav) = (fx.chk, fx.sav);
    let brk = fx
        .book
        .account("Brokerage", AccountType::Brokerage)
        .unwrap();
    let opening = fx.book.find_category("Opening Balance").unwrap().unwrap();
    let mut seed = InvInput::new(brk, InvAction::CashIn, date("2026-01-02"));
    seed.amount = Some(m("2000.00"));
    seed.counterpart = Some(Target::Category(opening));
    fx.book.invest(&seed).unwrap();

    // Quarterly dividend cash to Savings: money out of the brokerage.
    let id = create(&mut fx, &one_line(brk, Target::Account(sav), "-500.00"));
    let entered = enter(&mut fx, id, "2026-07-01").unwrap();
    assert_eq!(fx.book.balance(brk).unwrap(), m("1500.00"));
    assert_eq!(fx.book.balance(fx.sav).unwrap(), m("500.00"));
    assert_eq!(get(&fx, id).next_due, Some(date("2026-08-01")));
    let occ = schedules::occurrence(fx.book.conn(), id, date("2026-07-01"))
        .unwrap()
        .unwrap();
    assert_eq!(
        (occ.status, occ.txn),
        (OccurrenceStatus::Entered, Some(entered.txn))
    );
    let txn = ledger::get(fx.book.conn(), entered.txn).unwrap();
    assert_eq!(txn.source, TxnSource::Schedule { schedule: id.0 });
    assert_eq!(txn.memo, "move");

    // A deposit is a cash in.
    let id = create(&mut fx, &one_line(brk, Target::Account(chk), "250.00"));
    enter(&mut fx, id, "2026-07-01").unwrap();
    assert_eq!(fx.book.balance(brk).unwrap(), m("1750.00"));
    assert_eq!(fx.book.balance(fx.chk).unwrap(), m("4750.00"));
}

#[test]
fn a_transfer_from_a_bank_account_to_an_investment_account_enters_as_cash_in() {
    let mut fx = fx();
    let chk = fx.chk;
    let ira = fx.book.account("IRA", AccountType::TraditionalIra).unwrap();
    let id = create(&mut fx, &one_line(chk, Target::Account(ira), "-300.00"));
    enter(&mut fx, id, "2026-07-01").unwrap();
    assert_eq!(fx.book.balance(fx.chk).unwrap(), m("4700.00"));
    assert_eq!(fx.book.balance(ira).unwrap(), m("300.00"));

    // The other direction: a withdrawal from the IRA into checking.
    let id = create(&mut fx, &one_line(chk, Target::Account(ira), "100.00"));
    enter(&mut fx, id, "2026-07-01").unwrap();
    assert_eq!(fx.book.balance(ira).unwrap(), m("200.00"));
    assert_eq!(fx.book.balance(fx.chk).unwrap(), m("4800.00"));
}

#[test]
fn investment_schedules_refuse_splits_investment_pairs_and_linked_cash() {
    let mut fx = fx();
    let (chk, sav, rent) = (fx.chk, fx.sav, fx.rent);
    let brk = fx
        .book
        .account("Brokerage", AccountType::Brokerage)
        .unwrap();
    let ira = fx.book.account("IRA", AccountType::TraditionalIra).unwrap();
    let refused = |fx: &mut Fx, f: &ScheduleFields| {
        let err = fx.book.write(|tx| schedule::create(tx, f)).unwrap_err();
        assert!(matches!(err, Error::Invalid(_)), "{err:?}");
    };

    // Between two investment accounts.
    refused(&mut fx, &one_line(brk, Target::Account(ira), "-10.00"));
    // A split on an investment account, and a split to one.
    let mut split = one_line(brk, Target::Category(rent), "-10.00");
    split.lines.push(split.lines[0].clone());
    refused(&mut fx, &split);
    let mut split = one_line(chk, Target::Account(brk), "-10.00");
    split.lines.push(split.lines[0].clone());
    refused(&mut fx, &split);

    // Linked cash: schedule on the linked account instead.
    let mut f = kansha_core::persistence::accounts::get(fx.book.conn(), brk)
        .unwrap()
        .fields;
    if let Some(inv) = f.investment.as_mut() {
        inv.cash_mode = kansha_core::accounts::CashMode::Linked;
        inv.linked_cash_account = Some(sav);
    }
    fx.book
        .write(|tx| kansha_core::persistence::accounts::update(tx, brk, &f))
        .unwrap();
    refused(&mut fx, &one_line(brk, Target::Account(chk), "-10.00"));
    refused(&mut fx, &one_line(chk, Target::Account(brk), "-10.00"));
}

#[test]
fn an_investment_account_balance_is_not_projected() {
    let mut fx = fx();
    let brk = fx
        .book
        .account("Brokerage", AccountType::Brokerage)
        .unwrap();
    let err = schedule::projected_balances(
        fx.book.conn(),
        brk,
        date("2026-07-01"),
        date("2026-07-31"),
        date("2026-06-30"),
    )
    .unwrap_err();
    assert!(matches!(err, Error::Invalid(_)));
}

#[test]
fn deleting_a_scheduled_cash_out_gives_the_occurrence_back() {
    let mut fx = fx();
    let sav = fx.sav;
    let brk = fx
        .book
        .account("Brokerage", AccountType::Brokerage)
        .unwrap();
    let f = one_line(brk, Target::Account(sav), "-500.00");
    let id = create(&mut fx, &f);
    let entered = enter(&mut fx, id, "2026-07-01").unwrap();
    fx.book
        .write(|tx| kansha_core::invest::delete(tx, entered.txn, false))
        .unwrap();
    assert_eq!(fx.book.balance(sav).unwrap(), Money::ZERO);
    // Back in Due, as for a register transaction (REC-160).
    assert_eq!(get(&fx, id).next_due, Some(date("2026-07-01")));
}

#[test]
fn a_zero_amount_schedule_keeps_its_direction() {
    // 0.00 has no sign: the stored direction says payment or deposit
    // (REC-010), in the list and in the due list.
    let mut fx = fx();
    let mut f = rent_fields(&fx, "2026-07-01");
    f.lines[0].amount = Money::ZERO;
    f.amount_type = AmountType::Estimated;
    for d in Direction::ALL {
        f.direction = *d;
        let id = create(&mut fx, &f);
        assert_eq!(get(&fx, id).fields.direction, *d);
        let due = schedule::due_list(fx.book.conn(), date("2026-07-01")).unwrap();
        let view = due.iter().find(|v| v.schedule == id).unwrap();
        assert_eq!(view.direction, *d);
        fx.book.write(|tx| schedule::delete(tx, id)).unwrap();
    }
}

#[test]
fn lines_must_go_the_schedules_direction() {
    let mut fx = fx();
    let mut f = rent_fields(&fx, "2026-07-01");
    f.direction = Direction::Deposit;
    let err = fx.book.write(|tx| schedule::create(tx, &f)).unwrap_err();
    assert!(matches!(err, Error::Invalid(_)), "{err:?}");
}

#[test]
fn an_amount_entered_on_a_zero_payment_must_be_a_payment() {
    let mut fx = fx();
    let mut f = rent_fields(&fx, "2026-07-01");
    f.lines[0].amount = Money::ZERO;
    let id = create(&mut fx, &f);
    let due = date("2026-07-01");

    let r = fx
        .book
        .write(|tx| schedule::set_override(tx, id, due, None, Some(m("125.00"))));
    assert!(matches!(r, Err(Error::Invalid(_))), "{r:?}");
    let deposit = EnterEdits {
        amount: Some(m("125.00")),
        ..EnterEdits::default()
    };
    let r = fx
        .book
        .write(|tx| schedule::enter(tx, id, due, &deposit, false));
    assert!(matches!(r, Err(Error::Invalid(_))), "{r:?}");

    let payment = EnterEdits {
        amount: Some(m("-125.00")),
        ..EnterEdits::default()
    };
    let e = fx
        .book
        .write(|tx| schedule::enter(tx, id, due, &payment, false))
        .unwrap();
    let txn = kansha_core::persistence::ledger::get(fx.book.conn(), e.txn).unwrap();
    assert_eq!(txn.posting_for(fx.chk).unwrap().amount, m("-125.00"));
}

#[test]
fn a_schedule_from_an_entry_takes_its_direction() {
    let entry = kansha_core::ledger::Entry::new(AccountId(1), date("2026-07-01"), m("50.00"));
    let f = schedule::from_entry(&entry).unwrap();
    assert_eq!(f.direction, Direction::Deposit);
    let entry = kansha_core::ledger::Entry::new(AccountId(1), date("2026-07-01"), Money::ZERO);
    assert_eq!(
        schedule::from_entry(&entry).unwrap().direction,
        Direction::Payment
    );
}

/// REC-070, REC-030: auto-entry stops when "# left" runs out.
#[test]
fn auto_enter_stops_when_the_schedule_ends() {
    let mut fx = fx();
    let mut f = rent_fields(&fx, "2026-07-01");
    f.mode = EntryMode::Auto;
    f.end = End::AfterCount { count: 2 };
    let id = create(&mut fx, &f);
    let clock = FixedClock::new(date("2026-12-15"));
    let report = schedule::auto_enter_due(fx.book.db_mut(), &clock).unwrap();
    let dates: Vec<String> = report.entered.iter().map(|e| e.date.to_string()).collect();
    assert_eq!(dates, ["2026-07-01", "2026-08-01"]);
    assert_eq!(get(&fx, id).status, ScheduleStatus::Ended);
}

/// CAL-020: a skipped occurrence shows as done on its due date with the
/// schedule's amount; the account filter (CAL-040) applies to done ones
/// too.
#[test]
fn calendar_lists_skipped_occurrences() {
    let mut fx = fx();
    let id = create_rent(&mut fx, "2026-07-01");
    fx.book
        .write(|tx| schedule::skip(tx, id, date("2026-07-01")))
        .unwrap();
    let between = |accounts: &[AccountId]| {
        schedule::occurrences_between(
            fx.book.conn(),
            date("2026-07-01"),
            date("2026-07-31"),
            date("2026-06-30"),
            Some(accounts),
            true,
        )
        .unwrap()
    };
    let done = between(&[fx.chk]);
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].status, OccurrenceStatus::Skipped);
    assert_eq!(done[0].date, date("2026-07-01"));
    assert_eq!(done[0].amount, m("-1000.00"));
    assert!(between(&[fx.sav]).is_empty());
}

/// CAL-050: a split schedule in another account counts only its line
/// that transfers into the projected account; a schedule that does not
/// touch it counts nothing.
#[test]
fn projection_counts_the_split_line_that_transfers_in() {
    let mut fx = fx();
    let mut sv = rent_fields(&fx, "2026-07-15");
    sv.account = fx.sav;
    sv.recurrence.day1 = Some(15);
    sv.lines = vec![
        ScheduleLine {
            target: Target::Account(fx.chk),
            amount: m("-200.00"),
            memo: String::new(),
            tag: None,
        },
        ScheduleLine {
            target: Target::Category(fx.rent),
            amount: m("-100.00"),
            memo: String::new(),
            tag: None,
        },
    ];
    create(&mut fx, &sv);
    let mut other = rent_fields(&fx, "2026-07-01");
    other.account = fx.sav;
    create(&mut fx, &other);

    let days = schedule::projected_balances(
        fx.book.conn(),
        fx.chk,
        date("2026-06-30"),
        date("2026-07-31"),
        date("2026-06-30"),
    )
    .unwrap();
    let at = |d: &str| days.iter().find(|x| x.date == date(d)).unwrap().balance;
    assert_eq!(at("2026-07-14"), m("5000.00"));
    assert_eq!(at("2026-07-15"), m("5200.00"));
}

/// REC-100: a series edit that leaves no date after the last one acted
/// on ends the schedule.
#[test]
fn series_edit_with_nothing_left_ends_the_schedule() {
    let mut fx = fx();
    let id = create_rent(&mut fx, "2026-07-01");
    enter(&mut fx, id, "2026-07-01").unwrap();
    let mut f = rent_fields(&fx, "2026-07-01");
    f.end = End::OnDate {
        date: date("2026-07-15"),
    };
    fx.book.write(|tx| schedule::update(tx, id, &f)).unwrap();
    let s = get(&fx, id);
    assert_eq!(s.status, ScheduleStatus::Ended);
    assert_eq!(s.next_due, None);
}

/// Input checks (TEST-150 coverage group 2).
#[test]
fn schedule_input_checks() {
    let mut fx = fx();
    let ok = rent_fields(&fx, "2026-07-01");
    let mut f = ok.clone();
    f.remind_days = 366;
    let e = fx.book.write(|tx| schedule::create(tx, &f)).unwrap_err();
    assert!(e.to_string().contains("between 0 and 365"), "{e}");

    // One-time edits: only for an active schedule, and the amount only
    // on a single line.
    let mut f = ok.clone();
    f.recurrence = Recurrence::new(Frequency::Once, date("2026-07-01"));
    let once = create(&mut fx, &f);
    enter(&mut fx, once, "2026-07-01").unwrap();
    let e = fx
        .book
        .write(|tx| schedule::set_override(tx, once, date("2026-07-01"), None, None))
        .unwrap_err();
    assert!(e.to_string().contains("no more occurrences"), "{e}");
    let mut f = ok.clone();
    f.lines = vec![
        ScheduleLine {
            target: Target::Category(fx.rent),
            amount: m("-600.00"),
            memo: String::new(),
            tag: None,
        },
        ScheduleLine {
            target: Target::Account(fx.sav),
            amount: m("-400.00"),
            memo: String::new(),
            tag: None,
        },
    ];
    let split = create(&mut fx, &f);
    let e = fx
        .book
        .write(|tx| schedule::set_override(tx, split, date("2026-07-01"), None, Some(m("-1.00"))))
        .unwrap_err();
    assert!(e.to_string().contains("split cannot be changed"), "{e}");

    // Projection: a forward window of at most ten years, not for an
    // investment account.
    let brk = fx
        .book
        .account("Brokerage", AccountType::Brokerage)
        .unwrap();
    let today = date("2026-06-30");
    let project = |a, from: &str, to: &str| {
        schedule::projected_balances(fx.book.conn(), a, date(from), date(to), today)
            .unwrap_err()
            .to_string()
    };
    assert!(project(fx.chk, "2026-07-01", "2026-06-01").contains("before the start"));
    assert!(project(brk, "2026-07-01", "2026-08-01").contains("not projected"));
    assert!(project(fx.chk, "2026-07-01", "2036-07-10").contains("ten years"));
}

/// A cash schedule on an investment account is entered as scheduled; its
/// payee becomes the memo (REC-115).
#[test]
fn an_investment_cash_schedule_is_entered_as_scheduled() {
    let mut fx = fx();
    let sav = fx.sav;
    let brk = fx
        .book
        .account("Brokerage", AccountType::Brokerage)
        .unwrap();
    let mut f = one_line(brk, Target::Account(sav), "-500.00");
    f.memo = String::new();
    f.payee = Some(fx.book.payee("Vanguard").unwrap());
    let id = create(&mut fx, &f);

    let edited = schedule::prefill_entry(fx.book.conn(), id, date("2026-07-01")).unwrap();
    let edits = EnterEdits {
        entry: Some(edited),
        ..EnterEdits::default()
    };
    let e = fx
        .book
        .write(|tx| schedule::enter(tx, id, date("2026-07-01"), &edits, false))
        .unwrap_err();
    assert!(e.to_string().contains("entered as scheduled"), "{e}");

    let zero = EnterEdits {
        amount: Some(Money::ZERO),
        ..EnterEdits::default()
    };
    let e = fx
        .book
        .write(|tx| schedule::enter(tx, id, date("2026-07-01"), &zero, false))
        .unwrap_err();
    assert!(e.to_string().contains("needs an amount"), "{e}");

    let entered = enter(&mut fx, id, "2026-07-01").unwrap();
    let txn = ledger::get(fx.book.conn(), entered.txn).unwrap();
    assert_eq!(txn.memo, "Vanguard");
}

// ---------------------------------------------------------------------------
// Amount averaged from past payments (REC-065)
// ---------------------------------------------------------------------------

/// Estimated rent, its amount the average of the last `n` payments.
fn averaging(fx: &mut Fx, n: i64) -> ScheduleId {
    let mut f = rent_fields(fx, "2026-07-01");
    f.amount_type = AmountType::Estimated;
    f.average_of = Some(n);
    create(fx, &f)
}

fn pay(fx: &mut Fx, id: ScheduleId, due: &str, amount: &str) -> schedule::Entered {
    let edits = EnterEdits {
        entry: None,
        date: None,
        amount: Some(m(amount)),
    };
    fx.book
        .write(|tx| schedule::enter(tx, id, date(due), &edits, false))
        .unwrap()
}

fn amount(fx: &Fx, id: ScheduleId) -> Money {
    get(fx, id).fields.amount().unwrap()
}

#[test]
fn an_averaged_amount_is_zero_until_the_first_payment() {
    let mut fx = fx();
    // The typed 1000.00 is replaced: no payments yet.
    let id = averaging(&mut fx, 3);
    assert_eq!(amount(&fx, id), m("0.00"));
    assert_eq!(get(&fx, id).fields.direction, Direction::Payment);
}

/// covers: REC-065
#[test]
fn an_averaged_amount_follows_the_last_payments() {
    let mut fx = fx();
    let id = averaging(&mut fx, 3);
    // Fewer than 3: the average of those there are.
    pay(&mut fx, id, "2026-07-01", "-100.00");
    assert_eq!(amount(&fx, id), m("-100.00"));
    pay(&mut fx, id, "2026-08-01", "-200.00");
    assert_eq!(amount(&fx, id), m("-150.00"));
    // 601.00 / 3 = 200.333…
    pay(&mut fx, id, "2026-09-01", "-301.00");
    assert_eq!(amount(&fx, id), m("-200.33"));
    // Only the last 3: (200 + 301 + 400) / 3 = 300.333…
    pay(&mut fx, id, "2026-10-01", "-400.00");
    assert_eq!(amount(&fx, id), m("-300.33"));
    // Each change is in the schedule's history.
    let history = audit::history(fx.book.conn(), AuditEntity::Schedule, id.0).unwrap();
    assert!(history.len() >= 5, "{}", history.len());
}

#[test]
fn an_average_rounds_half_to_even() {
    let mut fx = fx();
    let id = averaging(&mut fx, 2);
    pay(&mut fx, id, "2026-07-01", "-100.00");
    pay(&mut fx, id, "2026-08-01", "-100.01");
    // 200.01 / 2 = 100.005 → 100.00 (even).
    assert_eq!(amount(&fx, id), m("-100.00"));
    pay(&mut fx, id, "2026-09-01", "-100.02");
    // 200.03 / 2 = 100.015 → 100.02 (even).
    assert_eq!(amount(&fx, id), m("-100.02"));
}

#[test]
fn an_average_follows_edits_voids_and_deletes_of_its_payments() {
    let mut fx = fx();
    let id = averaging(&mut fx, 3);
    let first = pay(&mut fx, id, "2026-07-01", "-100.00");
    let second = pay(&mut fx, id, "2026-08-01", "-200.00");
    let third = pay(&mut fx, id, "2026-09-01", "-300.00");
    assert_eq!(amount(&fx, id), m("-200.00"));

    // The real bill was 330.00, corrected in the register.
    let txn = fx.book.txn(third.txn).unwrap();
    let mut entry = ledger::Entry::from_txn(&txn, fx.chk).unwrap();
    entry.amount = m("-330.00");
    entry.lines[0].amount = m("-330.00");
    fx.book
        .write(|tx| ledger::update_entry(tx, third.txn, &entry, false))
        .unwrap();
    assert_eq!(amount(&fx, id), m("-210.00"));

    // A void payment is left out: (200 + 330) / 2.
    fx.book
        .write(|tx| ledger::void(tx, first.txn, false))
        .unwrap();
    assert_eq!(amount(&fx, id), m("-265.00"));

    // A deleted one too; only the 330.00 is left.
    fx.book
        .write(|tx| ledger::delete(tx, second.txn, false))
        .unwrap();
    assert_eq!(amount(&fx, id), m("-330.00"));
}

#[test]
fn an_average_going_the_other_way_is_zero() {
    let mut fx = fx();
    let id = averaging(&mut fx, 3);
    let e = pay(&mut fx, id, "2026-07-01", "-50.00");
    // Edited into a refund in the register.
    let txn = fx.book.txn(e.txn).unwrap();
    let mut entry = ledger::Entry::from_txn(&txn, fx.chk).unwrap();
    entry.amount = m("80.00");
    entry.lines[0].amount = m("80.00");
    fx.book
        .write(|tx| ledger::update_entry(tx, e.txn, &entry, false))
        .unwrap();
    assert_eq!(amount(&fx, id), m("0.00"));
}

#[test]
fn a_series_edit_keeps_the_average() {
    let mut fx = fx();
    let id = averaging(&mut fx, 3);
    pay(&mut fx, id, "2026-07-01", "-120.00");
    let mut f = get(&fx, id).fields;
    f.memo = "rent, edited".into();
    f.lines[0].amount = m("-999.00");
    fx.book.write(|tx| schedule::update(tx, id, &f)).unwrap();
    assert_eq!(amount(&fx, id), m("-120.00"));
    // Turned off, the typed amount stays.
    f.average_of = None;
    fx.book.write(|tx| schedule::update(tx, id, &f)).unwrap();
    assert_eq!(amount(&fx, id), m("-999.00"));
}

#[test]
fn only_estimated_one_line_remind_schedules_average() {
    let mut fx = fx();
    let mut ok = rent_fields(&fx, "2026-07-01");
    ok.amount_type = AmountType::Estimated;
    ok.average_of = Some(3);
    let refused = |fx: &mut Fx, f: &ScheduleFields, says: &str| {
        let e = fx.book.write(|tx| schedule::create(tx, f)).unwrap_err();
        assert!(e.to_string().contains(says), "{e}");
    };

    let mut f = ok.clone();
    f.amount_type = AmountType::Fixed;
    refused(&mut fx, &f, "only an estimated amount");

    let mut f = ok.clone();
    f.mode = EntryMode::Auto;
    refused(&mut fx, &f, "choose Remind");

    let mut f = ok.clone();
    f.lines[0].amount = m("-600.00");
    f.lines.push(ScheduleLine {
        target: Target::Account(fx.sav),
        amount: m("-400.00"),
        memo: String::new(),
        tag: None,
    });
    refused(&mut fx, &f, "split");

    for n in [0, 100] {
        let mut f = ok.clone();
        f.average_of = Some(n);
        refused(&mut fx, &f, "between 1 and 99");
    }
    assert!(fx.book.write(|tx| schedule::create(tx, &ok)).is_ok());
}

/// PAY-020 (#77): the register asks about a payee's next occurrence
/// however far ahead, not only one inside the reminder window; only the
/// next one, on that account.
#[test]
fn next_for_payee_offers_the_next_occurrence_however_far_ahead() {
    let mut fx = fx();
    let landlord = fx
        .book
        .write(|tx| payees::insert(tx, &PayeeFields::new("Landlord")))
        .unwrap()
        .id;
    let mut f = rent_fields(&fx, "2026-08-01");
    f.payee = Some(landlord);
    let id = create(&mut fx, &f);
    let today = date("2026-06-30");
    // A month away: not in the due list (3 days ahead), offered all the same.
    assert!(
        schedule::due_list(fx.book.conn(), today)
            .unwrap()
            .is_empty()
    );
    let next = schedule::next_for_payee(fx.book.conn(), landlord, fx.chk, today).unwrap();
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].schedule, id);
    assert_eq!(next[0].nominal, date("2026-08-01"));
    assert_eq!(next[0].amount, m("-1000.00"));
    assert!(next[0].actionable);
    // Another account, or once it is entered the one after.
    assert!(
        schedule::next_for_payee(fx.book.conn(), landlord, fx.sav, today)
            .unwrap()
            .is_empty()
    );
    enter(&mut fx, id, "2026-08-01").unwrap();
    let next = schedule::next_for_payee(fx.book.conn(), landlord, fx.chk, today).unwrap();
    assert_eq!(next[0].nominal, date("2026-09-01"));
}

/// PAY-025, CAT-030, TAG-020 (#80): the Used column counts each
/// transaction once however many of its lines use the category or tag,
/// plus each schedule; a subcategory's uses stay its own.
#[test]
fn usage_counts_transactions_once_and_schedules() {
    use kansha_core::persistence::{categories, tags};
    let mut fx = fx();
    let trip = fx.book.tag("Trip").unwrap();
    let idle = fx.book.tag("Idle").unwrap();
    let housing = fx.book.find_category("Housing").unwrap().unwrap();
    let landlord = fx.book.payee("Landlord").unwrap();
    // A split with both lines in Housing:Rent and both tagged Trip.
    let mut a = ledger::EntryLine::new(Target::Category(fx.rent), m("-300.00"));
    a.tags.push(trip);
    let mut b = ledger::EntryLine::new(Target::Category(fx.rent), m("-200.00"));
    b.tags.push(trip);
    fx.book
        .entry(fx.chk, date("2026-06-01"))
        .payee("Landlord")
        .amount(m("-500.00"))
        .line(a)
        .line(b)
        .save()
        .unwrap();
    // A schedule for Landlord, its line in Rent tagged Trip.
    let mut f = rent_fields(&fx, "2026-08-01");
    f.payee = Some(landlord);
    f.lines[0].tag = Some(trip);
    create(&mut fx, &f);

    let of = |list: Vec<kansha_core::categories::Usage>, id: i64| {
        list.into_iter().find(|u| u.id == id).map_or(0, |u| u.used)
    };
    let conn = fx.book.conn();
    assert_eq!(of(payees::usage(conn).unwrap(), landlord.0), 2);
    assert_eq!(of(categories::usage(conn).unwrap(), fx.rent.0), 2);
    assert_eq!(of(categories::usage(conn).unwrap(), housing.0), 0);
    assert_eq!(of(tags::usage(conn).unwrap(), trip.0), 2);
    assert_eq!(of(tags::usage(conn).unwrap(), idle.0), 0);
    // Only what is used is listed.
    assert!(tags::usage(conn).unwrap().iter().all(|u| u.used > 0));
}
