//! Repository tests: round trips, domain rules, and audit entries
//! (ACCT, CAT, PAY, TAG, AUD-010, INT-020).

use kansha_core::accounts::{
    AccountFields, AccountGroup, AccountId, AccountStatus, AccountType, CashMode, LotMethod,
    MmfMode, TaxTreatment,
};
use kansha_core::categories::{
    CategoryFields, CategoryKind, PayeeFields, SystemCategory, TagFields,
};
use kansha_core::persistence::audit::{self, AuditAction, AuditEntity};
use kansha_core::persistence::{accounts, categories, payees, settings, tags};
use kansha_core::{Db, Error, Money, Origin, Rate};
use rusqlite::params;

use crate::fixture::{clock, count, date, db};

fn write<T>(
    db: &mut Db,
    f: impl FnOnce(&kansha_core::Tx<'_>) -> kansha_core::Result<T>,
) -> kansha_core::Result<T> {
    db.write(&clock(), Origin::Ui, f)
}

// ---------------------------------------------------------------------------
// Accounts
// ---------------------------------------------------------------------------

#[test]
fn account_round_trip_with_defaults_and_audit() {
    let mut db = db();
    let mut f = AccountFields::new("  Joint Checking ", AccountType::Checking);
    f.interest_rate = Some("0.25".parse::<Rate>().unwrap());
    f.account_number = "123456789".into();
    f.opening_date = Some(date("2020-01-02"));
    let a = write(&mut db, |tx| accounts::insert(tx, &f)).unwrap();

    assert_eq!(a.fields.name, "Joint Checking");
    assert_eq!(a.fields.group, AccountGroup::Banking);
    assert_eq!(a.fields.tax_treatment, TaxTreatment::Taxable);
    assert_eq!(a.status, AccountStatus::Open);
    assert_eq!(a.created_at.to_string(), "2026-06-30T12:00:00Z");
    assert_eq!(accounts::get(db.conn(), a.id).unwrap(), a);

    let h = audit::history(db.conn(), AuditEntity::Account, a.id.0).unwrap();
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].action, AuditAction::Create);
    assert_eq!(h[0].origin, "ui");
    assert_eq!(h[0].before_json, None);
    let after = h[0].after_json.as_deref().unwrap();
    assert!(after.contains(r#""interest_rate":"0.25""#), "{after}");
    assert!(after.contains(r#""account_type":"checking""#), "{after}");
}

#[test]
fn investment_account_round_trip() {
    let mut db = db();
    let chk = write(&mut db, |tx| {
        accounts::insert(tx, &AccountFields::new("Checking", AccountType::Checking))
    })
    .unwrap();
    let mut f = AccountFields::new("Roth", AccountType::RothIra);
    if let Some(inv) = f.investment.as_mut() {
        inv.cash_mode = CashMode::Linked;
        inv.linked_cash_account = Some(chk.id);
        inv.mmf_mode = MmfMode::Security;
        inv.default_lot_method = LotMethod::MinTax;
    }
    // Minimum tax is available as an account default (LOT-115).
    let roth = write(&mut db, |tx| accounts::insert(tx, &f)).unwrap();
    assert_eq!(roth.fields, f);
    assert_eq!(roth.fields.tax_treatment, TaxTreatment::TaxExempt);
    assert_eq!(roth.fields.group, AccountGroup::Retirement);
}

#[test]
fn account_validation_messages() {
    let mut db = db();
    let mut f = AccountFields::new("Visa", AccountType::CreditCard);
    f.interest_rate = Some("19.99".parse().unwrap());
    assert!(matches!(
        write(&mut db, |tx| accounts::insert(tx, &f)),
        Err(Error::Invalid(_))
    ));

    let mut f = AccountFields::new("Checking", AccountType::Checking);
    f.credit_limit = Some(Money::from_cents(100));
    assert!(matches!(
        write(&mut db, |tx| accounts::insert(tx, &f)),
        Err(Error::Invalid(_))
    ));

    let f = AccountFields::new("   ", AccountType::Cash);
    assert!(matches!(
        write(&mut db, |tx| accounts::insert(tx, &f)),
        Err(Error::Invalid(_))
    ));

    let mut f = AccountFields::new("Brokerage", AccountType::Brokerage);
    if let Some(inv) = f.investment.as_mut() {
        inv.cash_mode = CashMode::Linked;
    }
    assert!(matches!(
        write(&mut db, |tx| accounts::insert(tx, &f)),
        Err(Error::Invalid(_))
    ));
    assert_eq!(count(&db, "account"), 0);
    assert_eq!(count(&db, "audit_log"), 0);
}

#[test]
fn account_names_are_unique_ignoring_case() {
    let mut db = db();
    write(&mut db, |tx| {
        accounts::insert(tx, &AccountFields::new("Savings", AccountType::Savings))
    })
    .unwrap();
    let r = write(&mut db, |tx| {
        accounts::insert(tx, &AccountFields::new("SAVINGS", AccountType::Savings))
    });
    assert!(matches!(r, Err(Error::Invalid(_))), "{r:?}");
}

#[test]
fn account_update_audits_before_and_after_and_type_is_fixed() {
    let mut db = db();
    let a = write(&mut db, |tx| {
        accounts::insert(tx, &AccountFields::new("Visa", AccountType::CreditCard))
    })
    .unwrap();
    let mut f = a.fields.clone();
    f.credit_limit = Some("5000.00".parse().unwrap());
    let b = write(&mut db, |tx| accounts::update(tx, a.id, &f)).unwrap();
    assert_eq!(b.fields.credit_limit, Some(Money::from_cents(500_000)));

    // No-op update writes no audit entry.
    write(&mut db, |tx| accounts::update(tx, a.id, &f)).unwrap();
    let h = audit::history(db.conn(), AuditEntity::Account, a.id.0).unwrap();
    assert_eq!(h.len(), 2);
    assert_eq!(h[1].action, AuditAction::Update);
    assert!(
        h[1].before_json
            .as_deref()
            .unwrap()
            .contains(r#""credit_limit":null"#)
    );
    assert!(
        h[1].after_json
            .as_deref()
            .unwrap()
            .contains(r#""credit_limit":"5000.00""#)
    );

    let mut g = f.clone();
    g.account_type = AccountType::Checking;
    g.credit_limit = None;
    assert!(matches!(
        write(&mut db, |tx| accounts::update(tx, a.id, &g)),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn checking_and_savings_can_be_switched_and_nothing_else() {
    // ACCT-010: Quicken bank accounts come in as Checking.
    let mut db = db();
    let a = write(&mut db, |tx| {
        accounts::insert(tx, &AccountFields::new("Rainy day", AccountType::Checking))
    })
    .unwrap();
    let mut f = a.fields.clone();
    f.account_type = AccountType::Savings;
    let b = write(&mut db, |tx| accounts::update(tx, a.id, &f)).unwrap();
    assert_eq!(b.fields, f, "only the type changes");
    let h = audit::history(db.conn(), AuditEntity::Account, a.id.0).unwrap();
    assert_eq!(h.len(), 2);
    let json = |s: &Option<String>| s.clone().unwrap();
    assert!(json(&h[1].before_json).contains(r#""account_type":"checking""#));
    assert!(json(&h[1].after_json).contains(r#""account_type":"savings""#));

    for t in [
        AccountType::MoneyMarket,
        AccountType::Cash,
        AccountType::OtherLiability,
    ] {
        let mut g = f.clone();
        g.account_type = t;
        assert!(matches!(
            write(&mut db, |tx| accounts::update(tx, a.id, &g)),
            Err(Error::Invalid(_))
        ));
    }

    // And back.
    let c = write(&mut db, |tx| accounts::update(tx, a.id, &a.fields)).unwrap();
    assert_eq!(c.fields, a.fields);
}

#[test]
fn close_and_reopen_account() {
    let mut db = db();
    let a = write(&mut db, |tx| {
        accounts::insert(tx, &AccountFields::new("Old", AccountType::Savings))
    })
    .unwrap();
    let closed = write(&mut db, |tx| accounts::close(tx, a.id, date("2026-06-30"))).unwrap();
    assert_eq!(closed.status, AccountStatus::Closed);
    assert_eq!(closed.closed_date, Some(date("2026-06-30")));
    assert!(matches!(
        write(&mut db, |tx| accounts::close(tx, a.id, date("2026-06-30"))),
        Err(Error::Invalid(_))
    ));
    let open = write(&mut db, |tx| accounts::reopen(tx, a.id)).unwrap();
    assert_eq!((open.status, open.closed_date), (AccountStatus::Open, None));
    let actions: Vec<_> = audit::history(db.conn(), AuditEntity::Account, a.id.0)
        .unwrap()
        .into_iter()
        .map(|r| r.action)
        .collect();
    assert_eq!(
        actions,
        [AuditAction::Create, AuditAction::Close, AuditAction::Reopen]
    );
}

#[test]
fn account_with_postings_cannot_be_deleted() {
    // ACCT-220
    let mut db = db();
    let a = write(&mut db, |tx| {
        accounts::insert(tx, &AccountFields::new("Chk", AccountType::Checking))
    })
    .unwrap();
    let unused = write(&mut db, |tx| {
        accounts::insert(tx, &AccountFields::new("Tmp", AccountType::Cash))
    })
    .unwrap();
    let opening = categories::system(db.conn(), SystemCategory::OpeningBalance).unwrap();
    let c = db.conn();
    c.execute(
        "INSERT INTO txn (txn_date, origin, created_at) VALUES ('2026-01-01', 'system', '2026-06-30T12:00:00Z')",
        [],
    )
    .unwrap();
    let t = c.last_insert_rowid();
    c.execute(
        "INSERT INTO posting (txn_id, line_no, account_id, amount) VALUES (?1, 1, ?2, 10000)",
        params![t, a.id.0],
    )
    .unwrap();
    c.execute(
        "INSERT INTO posting (txn_id, line_no, category_id, amount) VALUES (?1, 2, ?2, -10000)",
        params![t, opening.id.0],
    )
    .unwrap();

    let r = write(&mut db, |tx| accounts::delete(tx, a.id));
    assert_eq!(
        r,
        Err(Error::InUse {
            entity: "account",
            name: a.fields.name.clone()
        })
    );
    write(&mut db, |tx| accounts::delete(tx, unused.id)).unwrap();
    assert!(matches!(
        accounts::get(db.conn(), unused.id),
        Err(Error::NotFound { .. })
    ));
    let h = audit::history(db.conn(), AuditEntity::Account, unused.id.0).unwrap();
    assert_eq!(h.last().unwrap().action, AuditAction::Delete);
    // Only the successful delete was audited for `a`.
    assert_eq!(
        audit::history(db.conn(), AuditEntity::Account, a.id.0)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn failed_write_rolls_back_everything_including_audit() {
    // INT-020: all or nothing.
    let mut db = db();
    let r = write(&mut db, |tx| {
        accounts::insert(tx, &AccountFields::new("One", AccountType::Cash))?;
        accounts::insert(tx, &AccountFields::new("one", AccountType::Cash))
    });
    assert!(r.is_err());
    assert_eq!(count(&db, "account"), 0);
    assert_eq!(count(&db, "audit_log"), 0);
}

#[test]
fn accounts_list_in_group_then_sort_order() {
    let mut db = db();
    write(&mut db, |tx| {
        for (name, t, sort) in [
            ("Visa", AccountType::CreditCard, 0),
            ("Savings", AccountType::Savings, 2),
            ("Checking", AccountType::Checking, 1),
        ] {
            let mut f = AccountFields::new(name, t);
            f.sort_order = sort;
            accounts::insert(tx, &f)?;
        }
        Ok(())
    })
    .unwrap();
    let names: Vec<String> = accounts::list(db.conn())
        .unwrap()
        .into_iter()
        .map(|a| a.fields.name)
        .collect();
    assert_eq!(names, ["Checking", "Savings", "Visa"]);
}

/// ACCT-240: each account takes its group and its place in the whole
/// arrangement; only what changes is written and audited; an account
/// listed twice is refused.
#[test]
fn arranging_sets_groups_and_order() {
    use kansha_core::accounts::GroupOrder;
    let mut db = db();
    let ids = write(&mut db, |tx| {
        ["Checking", "Savings", "HSA"]
            .into_iter()
            .map(|n| {
                let t = match n {
                    "HSA" => AccountType::Hsa,
                    "Savings" => AccountType::Savings,
                    _ => AccountType::Checking,
                };
                Ok(accounts::insert(tx, &AccountFields::new(n, t))?.id)
            })
            .collect::<kansha_core::Result<Vec<AccountId>>>()
    })
    .unwrap();
    let (chk, sav, hsa) = (ids[0], ids[1], ids[2]);
    assert_eq!(
        accounts::get(db.conn(), hsa).unwrap().fields.group,
        AccountGroup::Other
    );
    let audits = count(&db, "audit_log");
    let all = write(&mut db, |tx| {
        accounts::arrange(
            tx,
            &[
                GroupOrder {
                    group: AccountGroup::Banking,
                    accounts: vec![sav, chk],
                },
                GroupOrder {
                    group: AccountGroup::Retirement,
                    accounts: vec![hsa],
                },
            ],
        )
    })
    .unwrap();
    let got: Vec<_> = all
        .iter()
        .map(|a| (a.fields.name.as_str(), a.fields.group, a.fields.sort_order))
        .collect();
    assert_eq!(
        got,
        vec![
            ("Savings", AccountGroup::Banking, 0),
            ("Checking", AccountGroup::Banking, 1),
            ("HSA", AccountGroup::Retirement, 2),
        ]
    );
    // Savings stays at 0; Checking moves to 1 and HSA to Retirement: two
    // updates. The same arrangement again writes nothing.
    assert_eq!(count(&db, "audit_log"), audits + 2);
    let again = [GroupOrder {
        group: AccountGroup::Banking,
        accounts: vec![sav, chk],
    }];
    write(&mut db, |tx| accounts::arrange(tx, &again)).unwrap();
    assert_eq!(count(&db, "audit_log"), audits + 2);
    let twice = [GroupOrder {
        group: AccountGroup::Banking,
        accounts: vec![sav, sav],
    }];
    assert!(matches!(
        write(&mut db, |tx| accounts::arrange(tx, &twice)),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn missing_account_is_not_found() {
    let db = db();
    assert_eq!(
        accounts::get(db.conn(), AccountId(99)),
        Err(Error::NotFound {
            entity: "account",
            id: 99
        })
    );
}

// ---------------------------------------------------------------------------
// Categories
// ---------------------------------------------------------------------------

#[test]
fn category_tree_lists_parents_before_children() {
    let mut db = db();
    write(&mut db, |tx| {
        let auto = categories::insert(tx, &CategoryFields::new("Auto", CategoryKind::Expense))?;
        categories::insert(
            tx,
            &CategoryFields::new("Fuel", CategoryKind::Expense).under(auto.id),
        )?;
        categories::insert(
            tx,
            &CategoryFields::new("Service", CategoryKind::Expense).under(auto.id),
        )?;
        categories::insert(tx, &CategoryFields::new("Bank Fees", CategoryKind::Expense))?;
        Ok(())
    })
    .unwrap();
    let names: Vec<String> = categories::list(db.conn())
        .unwrap()
        .into_iter()
        .filter(|c| c.system.is_none())
        .map(|c| c.fields.name)
        .collect();
    assert_eq!(names, ["Auto", "Fuel", "Service", "Bank Fees"]);
}

#[test]
fn create_path_finds_or_creates_each_level() {
    let mut db = db();
    let auto = write(&mut db, |tx| {
        categories::insert(tx, &CategoryFields::new("Auto", CategoryKind::Expense))
    })
    .unwrap();

    // A single new top-level category takes the given kind.
    let fuel = write(&mut db, |tx| {
        categories::create_path(tx, "Fuel", CategoryKind::Expense)
    })
    .unwrap();
    assert_eq!(fuel.fields.parent, None);
    assert_eq!(fuel.fields.kind, CategoryKind::Expense);

    // A missing subcategory goes under the existing parent, ignoring case,
    // and takes the parent's kind even when another kind is passed.
    let gas = write(&mut db, |tx| {
        categories::create_path(tx, " auto : Gas ", CategoryKind::Income)
    })
    .unwrap();
    assert_eq!(gas.fields.parent, Some(auto.id));
    assert_eq!(gas.fields.kind, CategoryKind::Expense);
    assert_eq!(gas.fields.name, "Gas");

    // Missing parents are created too, with the given kind.
    let fast = write(&mut db, |tx| {
        categories::create_path(tx, "Charity:Fast Offering", CategoryKind::Expense)
    })
    .unwrap();
    let charity = categories::get(db.conn(), fast.fields.parent.unwrap()).unwrap();
    assert_eq!(charity.fields.name, "Charity");
    assert_eq!(charity.fields.parent, None);

    // An existing path is returned as is; nothing new is created.
    let before = categories::list(db.conn()).unwrap().len();
    let again = write(&mut db, |tx| {
        categories::create_path(tx, "charity:fast offering", CategoryKind::Expense)
    })
    .unwrap();
    assert_eq!(again.id, fast.id);
    assert_eq!(categories::list(db.conn()).unwrap().len(), before);

    // An empty level is refused.
    for bad in ["", "Charity:", ":Fast", "A::B"] {
        let r = write(&mut db, |tx| {
            categories::create_path(tx, bad, CategoryKind::Expense)
        });
        assert!(matches!(r, Err(Error::Invalid(_))), "{bad:?}: {r:?}");
    }
}

#[test]
fn category_rules() {
    let mut db = db();
    let (auto, fuel) = write(&mut db, |tx| {
        let auto = categories::insert(tx, &CategoryFields::new("Auto", CategoryKind::Expense))?;
        let fuel = categories::insert(
            tx,
            &CategoryFields::new("Fuel", CategoryKind::Expense).under(auto.id),
        )?;
        Ok((auto, fuel))
    })
    .unwrap();

    // Sibling names unique ignoring case; same name elsewhere is fine.
    let dup = write(&mut db, |tx| {
        categories::insert(
            tx,
            &CategoryFields::new("FUEL", CategoryKind::Expense).under(auto.id),
        )
    });
    assert_eq!(
        dup.unwrap_err().to_string(),
        r#""Fuel" already exists under "Auto" (expense)"#
    );
    let top = write(&mut db, |tx| {
        categories::insert(tx, &CategoryFields::new("Fuel", CategoryKind::Expense))
    })
    .unwrap();

    // The one in the way may be of the other kind, and hidden.
    let mut f = top.fields.clone();
    f.hidden = true;
    write(&mut db, |tx| categories::update(tx, top.id, &f)).unwrap();
    let taken = r#""Fuel" already exists at the top level (expense, hidden)"#;
    let r = write(&mut db, |tx| {
        categories::insert(tx, &CategoryFields::new(" fuel ", CategoryKind::Income))
    });
    assert_eq!(r.unwrap_err().to_string(), taken);
    // Renaming or moving one says the same; its own name is no clash.
    let mut f = auto.fields.clone();
    f.name = "fuel".into();
    let r = write(&mut db, |tx| categories::update(tx, auto.id, &f));
    assert_eq!(r.unwrap_err().to_string(), taken);
    let mut f = fuel.fields.clone();
    f.parent = None;
    let r = write(&mut db, |tx| categories::update(tx, fuel.id, &f));
    assert_eq!(r.unwrap_err().to_string(), taken);
    let mut f = auto.fields.clone();
    f.name = "AUTO".into();
    write(&mut db, |tx| categories::update(tx, auto.id, &f)).unwrap();

    // Kind must match parent.
    let r = write(&mut db, |tx| {
        categories::insert(
            tx,
            &CategoryFields::new("Bonus", CategoryKind::Income).under(auto.id),
        )
    });
    assert!(matches!(r, Err(Error::Invalid(_))));

    // No ':' in a name (it separates path levels); rename refused too.
    let r = write(&mut db, |tx| {
        categories::insert(tx, &CategoryFields::new("Food:Out", CategoryKind::Expense))
    });
    assert!(
        matches!(&r, Err(Error::Invalid(msg)) if msg.contains("Parent")),
        "{r:?}"
    );
    let mut f = fuel.fields.clone();
    f.name = "Fuel:Diesel".into();
    assert!(matches!(
        write(&mut db, |tx| categories::update(tx, fuel.id, &f)),
        Err(Error::Invalid(_))
    ));

    // No cycles.
    let mut f = auto.fields.clone();
    f.parent = Some(fuel.id);
    assert!(matches!(
        write(&mut db, |tx| categories::update(tx, auto.id, &f)),
        Err(Error::Invalid(_))
    ));
    f.parent = Some(auto.id);
    assert!(matches!(
        write(&mut db, |tx| categories::update(tx, auto.id, &f)),
        Err(Error::Invalid(_))
    ));

    // In use (has a child) -> hide, don't delete.
    assert_eq!(
        write(&mut db, |tx| categories::delete(tx, auto.id)),
        Err(Error::InUse {
            entity: "category",
            name: "AUTO".into()
        })
    );
    write(&mut db, |tx| categories::delete(tx, fuel.id)).unwrap();
    write(&mut db, |tx| categories::delete(tx, auto.id)).unwrap();
}

#[test]
fn system_categories_are_protected() {
    let mut db = db();
    let div = categories::system(db.conn(), SystemCategory::Dividends).unwrap();
    assert_eq!(div.fields.kind, CategoryKind::Income);
    assert!(div.fields.tax_related);

    let mut f = div.fields.clone();
    f.name = "Divs".into();
    assert!(matches!(
        write(&mut db, |tx| categories::update(tx, div.id, &f)),
        Err(Error::Invalid(_))
    ));
    // Flags and visibility may change.
    let mut f = div.fields.clone();
    f.hidden = true;
    assert!(
        write(&mut db, |tx| categories::update(tx, div.id, &f))
            .unwrap()
            .fields
            .hidden
    );
    assert!(matches!(
        write(&mut db, |tx| categories::delete(tx, div.id)),
        Err(Error::Invalid(_))
    ));

    for s in SystemCategory::ALL {
        categories::system(db.conn(), *s).unwrap();
    }
    // Users can't create equity categories.
    let r = write(&mut db, |tx| {
        categories::insert(tx, &CategoryFields::new("Equity", CategoryKind::Equity))
    });
    assert!(matches!(r, Err(Error::Invalid(_))));
}

// ---------------------------------------------------------------------------
// Payees, tags, settings
// ---------------------------------------------------------------------------

#[test]
fn payee_memorized_defaults_round_trip() {
    let mut db = db();
    let (payee, groceries) = write(&mut db, |tx| {
        let groceries =
            categories::insert(tx, &CategoryFields::new("Groceries", CategoryKind::Expense))?;
        let tag = tags::insert(tx, &TagFields::new("Household"))?;
        let mut f = PayeeFields::new("Costco");
        f.default_category = Some(groceries.id);
        f.default_tag = Some(tag.id);
        f.default_amount = Some("-184.32".parse().unwrap());
        f.default_memo = "weekly".into();
        Ok((payees::insert(tx, &f)?, groceries))
    })
    .unwrap();
    let found = payees::find_by_name(db.conn(), "  COSTCO")
        .unwrap()
        .unwrap();
    assert_eq!(found, payee);
    assert_eq!(found.fields.default_amount, Some(Money::from_cents(-18432)));

    assert_eq!(payees::find_by_name(db.conn(), "Safeway").unwrap(), None);

    // Deleting a category or tag a payee only remembers clears that
    // default (audited on the payee) instead of refusing.
    let tag = found.fields.default_tag.unwrap();
    write(&mut db, |tx| categories::delete(tx, groceries.id)).unwrap();
    write(&mut db, |tx| tags::delete(tx, tag)).unwrap();
    let after = payees::get(db.conn(), payee.id).unwrap();
    assert_eq!(after.fields.default_category, None);
    assert_eq!(after.fields.default_tag, None);
    assert_eq!(after.fields.default_memo, "weekly");
    let actions: Vec<_> = audit::history(db.conn(), AuditEntity::Payee, payee.id.0)
        .unwrap()
        .into_iter()
        .map(|r| r.action)
        .collect();
    assert_eq!(
        actions,
        [
            AuditAction::Create,
            AuditAction::Update,
            AuditAction::Update
        ]
    );
}

#[test]
fn a_used_category_stays_a_payee_default_when_its_delete_is_refused() {
    let mut db = db();
    let (payee, food) = write(&mut db, |tx| {
        let food = categories::insert(tx, &CategoryFields::new("Food", CategoryKind::Expense))?;
        let mut f = PayeeFields::new("Grocer");
        f.default_category = Some(food.id);
        Ok((payees::insert(tx, &f)?, food))
    })
    .unwrap();
    // A transaction uses it too.
    write(&mut db, |tx| {
        let chk = accounts::insert(tx, &AccountFields::new("Checking", AccountType::Checking))?;
        let entry =
            kansha_core::ledger::Entry::new(chk.id, date("2026-01-05"), Money::from_cents(-500))
                .line(
                    kansha_core::ledger::Target::Category(food.id),
                    Money::from_cents(-500),
                );
        kansha_core::ledger::create_entry(tx, &entry)
    })
    .unwrap();
    assert!(matches!(
        write(&mut db, |tx| categories::delete(tx, food.id)),
        Err(Error::InUse { .. })
    ));
    let still = payees::get(db.conn(), payee.id).unwrap();
    assert_eq!(still.fields.default_category, Some(food.id));
}

#[test]
fn tags_rename_hide_delete() {
    let mut db = db();
    let t = write(&mut db, |tx| tags::insert(tx, &TagFields::new("Vacation"))).unwrap();
    let mut f = t.fields.clone();
    f.name = "Travel".into();
    f.hidden = true;
    let u = write(&mut db, |tx| tags::update(tx, t.id, &f)).unwrap();
    assert_eq!((u.fields.name.as_str(), u.fields.hidden), ("Travel", true));
    assert_eq!(tags::list(db.conn()).unwrap(), vec![u.clone()]);
    write(&mut db, |tx| tags::delete(tx, t.id)).unwrap();
    let actions: Vec<_> = audit::history(db.conn(), AuditEntity::Tag, t.id.0)
        .unwrap()
        .into_iter()
        .map(|r| r.action)
        .collect();
    assert_eq!(
        actions,
        [
            AuditAction::Create,
            AuditAction::Update,
            AuditAction::Delete
        ]
    );
}

#[test]
fn settings_set_get_remove() {
    let mut db = db();
    assert_eq!(settings::get(db.conn(), "tithe_percent").unwrap(), None);
    write(&mut db, |tx| settings::set(tx, "tithe_percent", "10")).unwrap();
    write(&mut db, |tx| settings::set(tx, "tithe_percent", "12")).unwrap();
    assert_eq!(
        settings::get(db.conn(), "tithe_percent")
            .unwrap()
            .as_deref(),
        Some("12")
    );
    write(&mut db, |tx| settings::remove(tx, "tithe_percent")).unwrap();
    assert_eq!(settings::get(db.conn(), "tithe_percent").unwrap(), None);
}

#[test]
fn import_origin_is_recorded_in_audit() {
    let mut db = db();
    db.conn()
        .execute(
            "INSERT INTO import_batch (source_file, format, created_at)
             VALUES ('x.qif', 'qif', '2026-06-30T12:00:00Z')",
            [],
        )
        .unwrap();
    let batch = db.conn().last_insert_rowid();
    let tag = db
        .write(&clock(), Origin::Import(batch), |tx| {
            tags::insert(tx, &TagFields::new("Imported"))
        })
        .unwrap();
    let h = audit::history(db.conn(), AuditEntity::Tag, tag.id.0).unwrap();
    assert_eq!(
        (h[0].origin.as_str(), h[0].import_batch_id),
        ("import", Some(batch))
    );
}

/// SET-040: the book's default lot method is what a new investment
/// account starts with; other accounts are unaffected. PRC-040: price
/// download is off until turned on.
#[test]
fn book_lot_method_is_the_new_account_default() {
    use kansha_core::settings as book;
    let mut db = db();
    let s = book::load(db.conn()).unwrap();
    assert_eq!(s.default_lot_method, LotMethod::Fifo);
    assert!(!s.price_download);
    let f =
        kansha_core::accounts::defaults(db.conn(), "Brokerage", AccountType::Brokerage).unwrap();
    assert_eq!(f.investment.unwrap().default_lot_method, LotMethod::Fifo);

    write(&mut db, |tx| {
        let mut s = book::load(tx.conn())?;
        s.default_lot_method = LotMethod::Hifo;
        s.price_download = true;
        book::save(tx, &s)
    })
    .unwrap();
    let s = book::load(db.conn()).unwrap();
    assert_eq!(s.default_lot_method, LotMethod::Hifo);
    assert!(s.price_download);
    let f = kansha_core::accounts::defaults(db.conn(), "Roth", AccountType::RothIra).unwrap();
    assert_eq!(f.investment.unwrap().default_lot_method, LotMethod::Hifo);
    let f = kansha_core::accounts::defaults(db.conn(), "Checking", AccountType::Checking).unwrap();
    assert!(f.investment.is_none());
}
