//! OFX and QFX bank and card downloads (MIG-207): OFX 1.x (SGML, leaf
//! elements left unclosed) and 2.x (XML). Only what the import needs is
//! read: each statement's account, its transactions, and its ledger
//! balance. Times and time zones are dropped; a transaction is dated by
//! the day the bank wrote.
//!
//! Signs are the bank's: a card charge is negative and a payment
//! positive, as in Kansha's register of a liability account; a bank
//! withdrawal is negative and a deposit positive.

use std::collections::{HashMap, HashSet};

use crate::date::Date;
use crate::money::Money;

/// One transaction (`STMTTRN`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfxTxn {
    pub fitid: String,
    pub trntype: String,
    pub date: Date,
    pub amount: Money,
    /// `NAME`, or `PAYEE`'s `NAME`, trimmed.
    pub name: String,
    pub memo: String,
    pub checknum: String,
}

/// One account's statement (`STMTRS` or `CCSTMTRS`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OfxStatement {
    /// The bank, as the file names it: `FID`, `INTU.BID`, `BANKID`, or
    /// `ORG`, the first given; empty when none is.
    pub bank: String,
    /// `ACCTID` as given; often masked but for the last digits.
    pub acct_id: String,
    /// `ACCTTYPE` (`CHECKING`, `CREDITLINE`, …); `CREDITCARD` for a
    /// card statement.
    pub acct_type: String,
    pub card: bool,
    pub currency: String,
    pub txns: Vec<OfxTxn>,
    /// `LEDGERBAL`: balance and its date.
    pub balance: Option<(Money, Date)>,
}

impl OfxStatement {
    /// A credit card's statement: `CCSTMTRS`, or a bank statement of a
    /// credit line.
    pub fn is_card(&self) -> bool {
        self.card || self.acct_type.eq_ignore_ascii_case("CREDITLINE")
    }

    /// The account as rows are kept by: a card's id; a bank account's id
    /// and type (#131), since some credit unions give a member's
    /// checking and savings one id.
    pub fn acct_key(&self) -> String {
        if self.is_card() {
            self.acct_id.clone()
        } else {
            format!("{}|{}", self.acct_id, self.acct_type.to_ascii_uppercase())
        }
    }

    /// The key an account is remembered by: bank and account.
    pub fn key(&self) -> String {
        format!("{}|{}", self.bank, self.acct_key())
    }

    /// The account id's last four digits; empty when it has none.
    pub fn last4(&self) -> String {
        last4(&self.acct_id)
    }
}

/// The last four digits of an account number, other characters left
/// out; fewer when it has fewer.
pub fn last4(number: &str) -> String {
    let digits: Vec<char> = number.chars().filter(char::is_ascii_digit).collect();
    digits[digits.len().saturating_sub(4)..].iter().collect()
}

/// Something in the file that could not be read, and is left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfxProblem {
    /// The transaction's; empty for the statement itself.
    pub fitid: String,
    pub message: String,
}

/// What a file holds.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OfxFile {
    pub statements: Vec<OfxStatement>,
    pub problems: Vec<OfxProblem>,
}

/// The OFX groups (aggregates) around what the readers here use, and
/// those that can stand beside it. A tag with no value is one of these,
/// or an empty field.
const GROUPS: [&str; 92] = [
    "OFX",
    "SIGNONMSGSRSV1",
    "SONRS",
    "STATUS",
    "FI",
    "SIGNUPMSGSRSV1",
    "ACCTINFOTRNRS",
    "ACCTINFORS",
    "ACCTINFO",
    // Banks and cards.
    "BANKMSGSRSV1",
    "STMTTRNRS",
    "STMTRS",
    "BANKACCTFROM",
    "BANKACCTTO",
    "BANKTRANLIST",
    "BANKTRANLISTP",
    "STMTTRN",
    "STMTTRNP",
    "PAYEE",
    "EXTDPAYEE",
    "CURRENCY",
    "ORIGCURRENCY",
    "IMAGEDATA",
    "LEDGERBAL",
    "AVAILBAL",
    "BALLIST",
    "BAL",
    "CREDITCARDMSGSRSV1",
    "CCSTMTTRNRS",
    "CCSTMTRS",
    "CCACCTFROM",
    "CCACCTTO",
    "REWARDINFO",
    "STMTENDTRNRS",
    "STMTENDRS",
    "CCSTMTENDTRNRS",
    "CCSTMTENDRS",
    "CLOSING",
    "CCCLOSING",
    // Investments.
    "INVSTMTMSGSRSV1",
    "INVSTMTTRNRS",
    "INVSTMTRS",
    "INVACCTFROM",
    "INVACCTTO",
    "INVTRANLIST",
    "INVTRAN",
    "INVBUY",
    "INVSELL",
    "SECID",
    "BUYDEBT",
    "BUYMF",
    "BUYOPT",
    "BUYOTHER",
    "BUYSTOCK",
    "CLOSUREOPT",
    "INCOME",
    "INVEXPENSE",
    "JRNLFUND",
    "JRNLSEC",
    "MARGININTEREST",
    "REINVEST",
    "RETOFCAP",
    "SELLDEBT",
    "SELLMF",
    "SELLOPT",
    "SELLOTHER",
    "SELLSTOCK",
    "SPLIT",
    "TRANSFER",
    "INVBANKTRAN",
    "INVPOSLIST",
    "INVPOS",
    "POSDEBT",
    "POSMF",
    "POSOPT",
    "POSOTHER",
    "POSSTOCK",
    "INVBAL",
    "INVOOLIST",
    "INV401K",
    "INV401KBAL",
    "SECLISTMSGSRSV1",
    "SECLISTTRNRS",
    "SECLIST",
    "SECINFO",
    "DEBTINFO",
    "MFINFO",
    "OPTINFO",
    "OTHERINFO",
    "STOCKINFO",
    "MFASSETCLASS",
    "PORTION",
];

/// The fields read here. Empty, they are left out, never a group.
const FIELDS: [&str; 41] = [
    "ACCTID",
    "ACCTTYPE",
    "AVAILCASH",
    "AVGCOSTBASIS",
    "BALAMT",
    "BANKID",
    "BRANCHID",
    "BROKERID",
    "CHECKNUM",
    "COMMISSION",
    "CURDEF",
    "CURRATE",
    "CURSYM",
    "DTASOF",
    "DTPOSTED",
    "DTSETTLE",
    "DTTRADE",
    "DTUSER",
    "FEES",
    "FID",
    "FITID",
    "INCOMETYPE",
    "INTU.BID",
    "LOAD",
    "MEMO",
    "NAME",
    "ORG",
    "REFNUM",
    "SECNAME",
    "SIC",
    "TFERACTION",
    "TICKER",
    "TOTAL",
    "TRNAMT",
    "TRNTYPE",
    "UNIQUEID",
    "UNIQUEIDTYPE",
    "UNITPRICE",
    "UNITS",
    "WITHHOLDING",
    "SRVRTID",
];

/// The currency a statement or a row is in, if it is not US dollars.
/// Kansha keeps dollars only; a file that does not say is in dollars.
pub(super) fn foreign(currency: &str) -> Option<String> {
    let c = currency.trim();
    (!c.is_empty() && !c.eq_ignore_ascii_case("USD")).then(|| c.to_ascii_uppercase())
}

/// The groups open at one place in the file. Closing one closes those
/// inside it; a close tag of a field, or of nothing open, is passed
/// over without a search.
#[derive(Default)]
pub(super) struct Groups {
    stack: Vec<String>,
    open: HashMap<String, usize>,
}

impl Groups {
    pub(super) fn push(&mut self, name: String) {
        *self.open.entry(name.clone()).or_default() += 1;
        self.stack.push(name);
    }

    /// Close `name`; false when it is not open.
    pub(super) fn close(&mut self, name: &str) -> bool {
        if !self.contains(name) {
            return false;
        }
        while let Some(top) = self.stack.pop() {
            if let Some(n) = self.open.get_mut(&top) {
                *n -= 1;
            }
            if top == name {
                break;
            }
        }
        true
    }

    pub(super) fn contains(&self, name: &str) -> bool {
        self.open.get(name).is_some_and(|&n| n > 0)
    }

    /// The innermost open group.
    pub(super) fn parent(&self) -> &str {
        self.stack.last().map_or("", String::as_str)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Token {
    Open(String),
    Close(String),
    Leaf(String, String),
}

/// Element names upper-cased; leaf values trimmed with entities decoded.
/// Each with the byte offset of its `<` in `text`. A tag with no value
/// starts a group when it is one of [`GROUPS`], or a name not known here
/// that the file closes; otherwise it is an empty field, left out.
pub(super) fn tokens(text: &str) -> Vec<(usize, Token)> {
    let mut out = raw_tokens(text);
    let closed: HashSet<String> = out
        .iter()
        .filter_map(|(_, t)| match t {
            Token::Close(name) => Some(name.clone()),
            _ => None,
        })
        .collect();
    out.retain(|(_, t)| match t {
        Token::Open(n) => {
            GROUPS.contains(&n.as_str()) || (closed.contains(n) && !FIELDS.contains(&n.as_str()))
        }
        _ => true,
    });
    out
}

fn raw_tokens(text: &str) -> Vec<(usize, Token)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        let at = text.len() - rest.len() + start;
        let after = &rest[start + 1..];
        let Some(end) = after.find('>') else { break };
        let tag = after[..end].trim();
        let tail = &after[end + 1..];
        let next = tail.find('<').unwrap_or(tail.len());
        let value = tail[..next].trim();
        rest = &tail[next..];
        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            out.push((at, Token::Close(name.trim().to_ascii_uppercase())));
        } else {
            let name = tag.trim_end_matches('/').trim().to_ascii_uppercase();
            if tag.ends_with('/') {
                // `<CHECKNUM/>`: nothing in it.
            } else if value.is_empty() {
                out.push((at, Token::Open(name)));
            } else {
                out.push((at, Token::Leaf(name, entities(value))));
            }
        }
    }
    out
}

fn entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        // An entity is short: no need to look further for its end.
        let decoded = tail.bytes().take(11).position(|b| b == b';').and_then(|j| {
            let name = &tail[1..j];
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                _ => name
                    .strip_prefix("#x")
                    .or_else(|| name.strip_prefix("#X"))
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .or_else(|| name.strip_prefix('#').and_then(|d| d.parse().ok()))
                    .and_then(char::from_u32),
            };
            c.map(|c| (c, j))
        });
        match decoded {
            Some((c, j)) => {
                out.push(c);
                rest = &tail[j + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// `YYYYMMDD…`: the day only.
pub(super) fn date(s: &str) -> Result<Date, String> {
    let d = s.get(..8).filter(|d| d.bytes().all(|b| b.is_ascii_digit()));
    let d = d.ok_or_else(|| format!("“{s}” is not a date"))?;
    let n = |r: std::ops::Range<usize>| d[r].parse::<u32>().unwrap_or(0);
    let year = i32::try_from(n(0..4)).unwrap_or(0);
    Date::from_ymd(year, n(4..6), n(6..8)).map_err(|_| format!("“{s}” is not a date"))
}

/// `-12.34`, `+5`, `-.50`, `12,34` (comma as the decimal point).
fn amount(s: &str) -> Result<Money, String> {
    let bad = || format!("“{s}” is not an amount");
    let mut t: String = s.trim().trim_start_matches('+').to_string();
    if t.contains(',') && !t.contains('.') {
        t = t.replace(',', ".");
    }
    if let Some((i, f)) = t.split_once('.') {
        let f = f.trim_end_matches('0');
        let i = match i {
            "" => "0",
            "-" => "-0",
            i => i,
        };
        t = if f.is_empty() {
            i.to_string()
        } else {
            format!("{i}.{f}")
        };
    }
    t.parse::<Money>()
        .map_err(|_| bad())?
        .within_limit()
        .map_err(|e| format!("“{s}”: {e}"))
}

#[derive(Default)]
struct TxnFields {
    fitid: String,
    trntype: String,
    dtposted: String,
    trnamt: String,
    name: String,
    memo: String,
    checknum: String,
    /// `CURRENCY`'s `CURSYM`: the amount is in it. (`ORIGCURRENCY` says
    /// only what it was before the bank converted it.)
    currency: String,
}

impl TxnFields {
    fn read(self) -> Result<OfxTxn, OfxProblem> {
        let read = match foreign(&self.currency) {
            Some(c) => Err(format!("it is in {c}, not US dollars")),
            None => date(&self.dtposted).and_then(|d| Ok((d, amount(&self.trnamt)?))),
        };
        match read {
            Ok((date, amount)) => Ok(OfxTxn {
                fitid: self.fitid,
                trntype: self.trntype,
                date,
                amount,
                name: self.name,
                memo: self.memo,
                checknum: self.checknum,
            }),
            Err(message) => Err(OfxProblem {
                fitid: self.fitid,
                message,
            }),
        }
    }
}

/// A statement being read.
#[derive(Default)]
struct Reading {
    s: OfxStatement,
    bank_id: String,
    problems: Vec<OfxProblem>,
}

impl Reading {
    /// "The statement for the account ending 1234", for a message.
    fn label(&self) -> String {
        match self.s.last4().as_str() {
            "" => "a statement".into(),
            d => format!("the statement for the account ending {d}"),
        }
    }

    fn problem(&mut self, message: String) {
        self.problems.push(OfxProblem {
            fitid: String::new(),
            message,
        });
    }

    /// The statement, or why the whole of it is refused.
    fn finish(mut self, ids: &(String, String, String)) -> (Option<OfxStatement>, Vec<OfxProblem>) {
        let refused = if let Some(c) = foreign(&self.s.currency) {
            Some(format!(
                "{} is in {c}; Kansha keeps US dollars only, so it is not imported",
                self.label()
            ))
        } else if self.s.acct_id.trim().is_empty() {
            Some("a statement has no account number, so it is not imported".into())
        } else {
            None
        };
        if let Some(message) = refused {
            let fitid = String::new();
            return (None, vec![OfxProblem { fitid, message }]);
        }
        if self.s.card && self.s.acct_type.is_empty() {
            self.s.acct_type = "CREDITCARD".into();
        }
        let (fid, bid, org) = ids;
        self.s.bank = [fid, bid, &self.bank_id, org]
            .into_iter()
            .find(|v| !v.is_empty())
            .cloned()
            .unwrap_or_default();
        (Some(self.s), self.problems)
    }
}

/// Read a download. A file with no statement to import is an error; a
/// transaction or a balance that cannot be read, or that never ends, is a
/// problem, the rest still read. So is a statement in another currency,
/// with no account number, or cut off, when the file holds others.
pub fn parse(text: &str) -> Result<OfxFile, String> {
    let start = text
        .find("<OFX>")
        .or_else(|| text.find("<ofx>"))
        .ok_or("not an OFX file (no <OFX>)")?;
    let mut file = OfxFile::default();
    let mut groups = Groups::default();
    let mut bank_ids = (String::new(), String::new(), String::new()); // FID, INTU.BID, ORG
    let mut stmt: Option<Reading> = None;
    let mut txn: Option<TxnFields> = None;
    let mut bal = (String::new(), String::new());

    // A transaction whose end is missing: listed, not guessed at.
    fn cut_off(txn: &mut Option<TxnFields>, stmt: &mut Option<Reading>) {
        if let (Some(f), Some(r)) = (txn.take(), stmt.as_mut()) {
            r.problems.push(OfxProblem {
                fitid: f.fitid,
                message: "its end is missing (no </STMTTRN>)".into(),
            });
        }
    }
    fn unfinished(r: Reading) -> OfxProblem {
        OfxProblem {
            fitid: String::new(),
            message: format!(
                "{} is cut off, so its {} transactions are not imported",
                r.label(),
                r.s.txns.len()
            ),
        }
    }

    for (_, t) in tokens(&text[start..]) {
        match t {
            Token::Open(name) => {
                match name.as_str() {
                    "STMTRS" | "CCSTMTRS" => {
                        cut_off(&mut txn, &mut stmt);
                        file.problems.extend(stmt.take().map(unfinished));
                        stmt = Some(Reading {
                            s: OfxStatement {
                                card: name == "CCSTMTRS",
                                ..OfxStatement::default()
                            },
                            ..Reading::default()
                        });
                    }
                    "STMTTRN" => {
                        cut_off(&mut txn, &mut stmt);
                        txn = Some(TxnFields::default());
                    }
                    "LEDGERBAL" => {
                        cut_off(&mut txn, &mut stmt);
                        bal = (String::new(), String::new());
                    }
                    "AVAILBAL" => cut_off(&mut txn, &mut stmt),
                    _ => {}
                }
                groups.push(name);
            }
            Token::Close(name) => {
                // A close tag of a leaf (OFX 2.x) is not open.
                if !groups.close(&name) {
                    continue;
                }
                if name != "STMTTRN" && !groups.contains("STMTTRN") {
                    cut_off(&mut txn, &mut stmt);
                }
                match name.as_str() {
                    "STMTTRN" => {
                        if let (Some(f), Some(r)) = (txn.take(), stmt.as_mut()) {
                            match f.read() {
                                Ok(t) => r.s.txns.push(t),
                                Err(p) => r.problems.push(p),
                            }
                        }
                    }
                    "LEDGERBAL" => {
                        if let Some(r) = stmt.as_mut() {
                            match amount(&bal.0).and_then(|a| Ok((a, date(&bal.1)?))) {
                                Ok(b) => r.s.balance = Some(b),
                                Err(e) => r.problem(format!(
                                    "the statement's balance cannot be read, so none is offered to Reconcile: {e}"
                                )),
                            }
                        }
                    }
                    "STMTRS" | "CCSTMTRS" => {
                        if let Some(r) = stmt.take() {
                            let (s, problems) = r.finish(&bank_ids);
                            file.statements.extend(s);
                            file.problems.extend(problems);
                        }
                    }
                    _ => {}
                }
            }
            Token::Leaf(name, value) => {
                let parent = groups.parent();
                if let Some(f) = txn.as_mut() {
                    match (parent, name.as_str()) {
                        (_, "FITID") => f.fitid = value,
                        (_, "TRNTYPE") => f.trntype = value,
                        (_, "DTPOSTED") => f.dtposted = value,
                        (_, "TRNAMT") => f.trnamt = value,
                        ("STMTTRN", "NAME") => f.name = value,
                        ("PAYEE", "NAME") if f.name.is_empty() => f.name = value,
                        (_, "MEMO") => f.memo = value,
                        (_, "CHECKNUM") => f.checknum = value,
                        ("CURRENCY", "CURSYM") => f.currency = value,
                        _ => {}
                    }
                    continue;
                }
                match (parent, name.as_str()) {
                    ("FI", "FID") => bank_ids.0 = value,
                    ("FI", "ORG") => bank_ids.2 = value,
                    (_, "INTU.BID") => bank_ids.1 = value,
                    ("LEDGERBAL", "BALAMT") => bal.0 = value,
                    ("LEDGERBAL", "DTASOF") => bal.1 = value,
                    _ => {
                        if let Some(r) = stmt.as_mut() {
                            match (parent, name.as_str()) {
                                ("BANKACCTFROM" | "CCACCTFROM", "ACCTID") => r.s.acct_id = value,
                                ("BANKACCTFROM", "ACCTTYPE") => r.s.acct_type = value,
                                ("BANKACCTFROM", "BANKID") => r.bank_id = value,
                                (_, "CURDEF") => r.s.currency = value,
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
    }
    cut_off(&mut txn, &mut stmt);
    file.problems.extend(stmt.take().map(unfinished));
    if file.statements.is_empty() {
        if text.to_ascii_uppercase().contains("<INVSTMTRS>") {
            return Err(
                "the file holds no bank or card statement: it is an investment \
                        download; use File > Import > Vanguard or Fidelity… instead"
                    .into(),
            );
        }
        // Every statement was refused: say why.
        let why: Vec<String> = file.problems.into_iter().map(|p| p.message).collect();
        if !why.is_empty() {
            return Err(why.join("; "));
        }
        return Err("the file holds no bank or card statement".into());
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        s.parse().unwrap()
    }

    fn m(s: &str) -> Money {
        s.parse().unwrap()
    }

    /// Shaped like a card company's QFX: OFX 1.02 SGML, a card
    /// statement, times with a zone.
    const CARD_SGML: &str = "OFXHEADER:100\r\nDATA:OFXSGML\r\nVERSION:102\r\nCHARSET:1252\r\n\r\n\
<OFX><SIGNONMSGSRSV1><SONRS><STATUS><CODE>0<SEVERITY>INFO</STATUS>\
<DTSERVER>20231106120000[0:GMT]<LANGUAGE>ENG<FI><ORG>B1<FID>10898</FI>\
<INTU.BID>10898</SONRS></SIGNONMSGSRSV1>\
<CREDITCARDMSGSRSV1><CCSTMTTRNRS><TRNUID>1<STATUS><CODE>0<SEVERITY>INFO</STATUS>\
<CCSTMTRS><CURDEF>USD<CCACCTFROM><ACCTID>123456789-5063</CCACCTFROM>\
<BANKTRANLIST><DTSTART>20231001120000[0:GMT]<DTEND>20231102120000[0:GMT]\
<STMTTRN><TRNTYPE>DEBIT<DTPOSTED>20231102120000[0:GMT]<TRNAMT>-42.17\
<FITID>2023110224692163306100015123456<NAME>CORNER GROCERY &amp; DELI</STMTTRN>\
<STMTTRN><TRNTYPE>CREDIT<DTPOSTED>20231025120000[0:GMT]<TRNAMT>250.00\
<FITID>2023102524692163306100015654321<NAME>Payment Thank You-Mobile</STMTTRN>\
</BANKTRANLIST><LEDGERBAL><BALAMT>-1234.56<DTASOF>20231106120000[0:GMT]</LEDGERBAL>\
<AVAILBAL><BALAMT>3000.00<DTASOF>20231106120000[0:GMT]</AVAILBAL>\
</CCSTMTRS></CCSTMTTRNRS></CREDITCARDMSGSRSV1></OFX>";

    /// Shaped like a card company's OFX sent as a bank statement with a
    /// credit line: masked account id, no FI block, no time zone.
    const CREDITLINE_SGML: &str = "OFXHEADER:100\nDATA:OFXSGML\nVERSION:102\n\n<OFX>\n\
<SIGNONMSGSRSV1>\n<SONRS>\n<STATUS>\n<CODE>0\n<SEVERITY>INFO\n</STATUS>\n\
<DTSERVER>20231019090000\n<LANGUAGE>ENG\n</SONRS>\n</SIGNONMSGSRSV1>\n\
<BANKMSGSRSV1>\n<STMTTRNRS>\n<TRNUID>0\n<STMTRS>\n<CURDEF>USD\n<BANKACCTFROM>\n\
<BANKID>12345678\n<ACCTID>XXXXXXXXXXXX5652\n<ACCTTYPE>CREDITLINE\n</BANKACCTFROM>\n\
<BANKTRANLIST>\n<DTSTART>20230920090000\n<DTEND>20231019090000\n\
<STMTTRN>\n<TRNTYPE>DEBIT\n<DTPOSTED>20231019090000\n<TRNAMT>-9.99\n\
<FITID>20231019123456\n<NAME>STREAMING SERVICE \n</STMTTRN>\n\
<STMTTRN>\n<TRNTYPE>DEBIT\n<DTPOSTED>20231018090000\n<TRNAMT>-.50\n\
<FITID>20231018654321\n<NAME>PARKING\n<MEMO>meter 12\n</STMTTRN>\n\
</BANKTRANLIST>\n<LEDGERBAL>\n<BALAMT>-512.30\n<DTASOF>20231019090000\n</LEDGERBAL>\n\
</STMTRS>\n</STMTTRNRS>\n</BANKMSGSRSV1>\n</OFX>\n";

    const CHECKING_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<?OFX OFXHEADER="200" VERSION="220" SECURITY="NONE"?>
<OFX>
  <SIGNONMSGSRSV1><SONRS><STATUS><CODE>0</CODE><SEVERITY>INFO</SEVERITY></STATUS>
    <FI><ORG>Example Bank</ORG><FID>1234</FID></FI></SONRS></SIGNONMSGSRSV1>
  <BANKMSGSRSV1><STMTTRNRS><STMTRS>
    <CURDEF>USD</CURDEF>
    <BANKACCTFROM><BANKID>011000015</BANKID><ACCTID>000123456789</ACCTID><ACCTTYPE>CHECKING</ACCTTYPE></BANKACCTFROM>
    <BANKTRANLIST>
      <STMTTRN>
        <TRNTYPE>CHECK</TRNTYPE><DTPOSTED>20240105</DTPOSTED><TRNAMT>-100.00</TRNAMT>
        <FITID>A1</FITID><CHECKNUM>1042</CHECKNUM>
        <PAYEE><NAME>Landlord</NAME><ADDR1>1 Main</ADDR1></PAYEE>
      </STMTTRN>
      <STMTTRN>
        <TRNTYPE>DEP</TRNTYPE><DTPOSTED>20240106</DTPOSTED><TRNAMT>+1500</TRNAMT>
        <FITID>A2</FITID><NAME>PAYROLL</NAME><MEMO>Jan</MEMO>
      </STMTTRN>
    </BANKTRANLIST>
    <LEDGERBAL><BALAMT>2400.10</BALAMT><DTASOF>20240107</DTASOF></LEDGERBAL>
  </STMTRS></STMTTRNRS></BANKMSGSRSV1>
</OFX>
"#;

    #[test]
    fn reads_a_card_statement_in_sgml() {
        let f = parse(CARD_SGML).unwrap();
        assert!(f.problems.is_empty());
        let [s] = f.statements.as_slice() else {
            panic!("one statement")
        };
        assert!(s.card);
        assert_eq!(s.bank, "10898");
        assert_eq!(s.acct_id, "123456789-5063");
        assert_eq!(s.last4(), "5063");
        assert_eq!(s.acct_type, "CREDITCARD");
        assert_eq!(s.currency, "USD");
        assert_eq!(s.balance, Some((m("-1234.56"), d("2023-11-06"))));
        assert_eq!(s.txns.len(), 2);
        let t = &s.txns[0];
        assert_eq!(t.date, d("2023-11-02"));
        assert_eq!(t.amount, m("-42.17"));
        assert_eq!(t.name, "CORNER GROCERY & DELI");
        assert_eq!(t.fitid, "2023110224692163306100015123456");
        assert_eq!(s.txns[1].amount, m("250.00"));
    }

    #[test]
    fn reads_a_credit_line_bank_statement_with_masked_id() {
        let f = parse(CREDITLINE_SGML).unwrap();
        let s = &f.statements[0];
        assert!(!s.card);
        assert_eq!(s.acct_type, "CREDITLINE");
        assert_eq!(s.bank, "12345678");
        assert_eq!(s.last4(), "5652");
        assert_eq!(s.key(), "12345678|XXXXXXXXXXXX5652");
        assert_eq!(s.txns[0].name, "STREAMING SERVICE");
        assert_eq!(s.txns[0].date, d("2023-10-19"));
        assert_eq!(s.txns[1].amount, m("-0.50"));
        assert_eq!(s.txns[1].memo, "meter 12");
        assert_eq!(s.balance, Some((m("-512.30"), d("2023-10-19"))));
    }

    #[test]
    fn reads_xml_with_payee_aggregates_and_closed_leaves() {
        let f = parse(CHECKING_XML).unwrap();
        let s = &f.statements[0];
        assert_eq!(s.bank, "1234");
        assert_eq!(s.acct_type, "CHECKING");
        assert_eq!(s.last4(), "6789");
        assert_eq!(s.txns[0].name, "Landlord");
        assert_eq!(s.txns[0].checknum, "1042");
        assert_eq!(s.txns[1].amount, m("1500.00"));
        assert_eq!(s.txns[1].memo, "Jan");
        assert_eq!(s.balance, Some((m("2400.10"), d("2024-01-07"))));
    }

    #[test]
    fn a_bad_row_is_a_problem_and_the_rest_is_read() {
        let text = CREDITLINE_SGML.replace("<TRNAMT>-9.99", "<TRNAMT>abc");
        let f = parse(&text).unwrap();
        assert_eq!(f.statements[0].txns.len(), 1);
        assert_eq!(f.problems.len(), 1);
        assert_eq!(f.problems[0].fitid, "20231019123456");
    }

    #[test]
    fn refuses_what_is_not_a_statement() {
        assert!(parse("!Type:Bank\nD1/2/23\n^").is_err());
        assert!(parse("<OFX><SIGNONMSGSRSV1></SIGNONMSGSRSV1></OFX>").is_err());
        let inv = "<OFX><INVSTMTMSGSRSV1><INVSTMTTRNRS><INVSTMTRS></INVSTMTRS>\
                   </INVSTMTTRNRS></INVSTMTMSGSRSV1></OFX>";
        let e = parse(inv).err().unwrap_or_default();
        assert!(e.contains("Vanguard or Fidelity"), "{e}");
    }

    #[test]
    fn amounts_and_last_digits() {
        assert_eq!(amount("12,34").unwrap(), m("12.34"));
        assert_eq!(amount("-12.3400").unwrap(), m("-12.34"));
        assert!(amount("1.234").is_err());
        assert_eq!(last4("12"), "12");
        assert_eq!(last4("****"), "");
    }

    /// FA-30: a statement in another currency is refused by name; one in
    /// dollars beside it is still read.
    #[test]
    fn a_statement_in_another_currency_is_refused_by_name() {
        let eur = CARD_SGML.replace("<CURDEF>USD", "<CURDEF>EUR");
        let e = parse(&eur).unwrap_err();
        assert!(e.contains("5063") && e.contains("EUR"), "{e}");

        let second = eur[eur.find("<CREDITCARDMSGSRSV1>").unwrap()..].to_string();
        let both = CREDITLINE_SGML.replace("</OFX>", &second);
        let f = parse(&both).unwrap();
        assert_eq!(f.statements.len(), 1);
        assert_eq!(f.statements[0].last4(), "5652");
        assert_eq!(f.problems.len(), 1);
        assert!(f.problems[0].message.contains("EUR"));

        // No CURDEF: dollars.
        let none = CARD_SGML.replace("<CURDEF>USD", "");
        assert_eq!(parse(&none).unwrap().statements.len(), 1);
    }

    /// FA-30: `CURRENCY` says the amount is in it; `ORIGCURRENCY` that it
    /// was converted.
    #[test]
    fn a_row_in_another_currency_is_listed_and_a_converted_one_is_read() {
        let row = |group: &str| {
            let c = format!("<{group}><CURRATE>1.1<CURSYM>EUR</{group}><NAME>PARKING");
            parse(&CREDITLINE_SGML.replace("<NAME>PARKING", &c)).unwrap()
        };
        let f = row("CURRENCY");
        assert_eq!(f.statements[0].txns.len(), 1);
        assert_eq!(f.problems[0].fitid, "20231018654321");
        assert!(f.problems[0].message.contains("EUR"));
        let f = row("ORIGCURRENCY");
        assert_eq!(f.statements[0].txns.len(), 2);
        assert!(f.problems.is_empty());
        assert_eq!(f.statements[0].txns[1].name, "PARKING");
    }

    /// FA-31: an empty field is not the start of a group.
    #[test]
    fn an_empty_field_loses_neither_the_payee_nor_the_account() {
        for empty in [
            "<CHECKNUM>",
            "<CHECKNUM/>",
            "<CHECKNUM></CHECKNUM>",
            "<X.NEW>",
        ] {
            let f = parse(
                &CREDITLINE_SGML.replace("<NAME>PARKING", &format!("{empty}\n<NAME>PARKING")),
            )
            .unwrap();
            assert_eq!(f.statements[0].txns[1].name, "PARKING", "{empty}");
        }
        for empty in ["<BRANCHID>", "<BRANCHID/>", "<BRANCHID></BRANCHID>"] {
            let f =
                parse(&CREDITLINE_SGML.replace("<ACCTID>", &format!("{empty}\n<ACCTID>"))).unwrap();
            assert_eq!(
                f.statements[0].key(),
                "12345678|XXXXXXXXXXXX5652",
                "{empty}"
            );
        }
        // A group not known here, closed in the file, is still one.
        let f = parse(&CREDITLINE_SGML.replace(
            "<NAME>PARKING",
            "<NAME>PARKING<BANK.EXTRA><NAME>other</BANK.EXTRA>",
        ))
        .unwrap();
        assert_eq!(f.statements[0].txns[1].name, "PARKING");
    }

    #[test]
    fn a_statement_with_no_account_number_is_refused() {
        let e =
            parse(&CREDITLINE_SGML.replace("<ACCTID>XXXXXXXXXXXX5652", "<ACCTID>")).unwrap_err();
        assert!(e.contains("no account number"), "{e}");
    }

    /// FA-32: what is left out is listed.
    #[test]
    fn a_transaction_that_never_ends_and_an_unreadable_balance_are_listed() {
        // The first row's end is missing; the second is read.
        let f = parse(&CREDITLINE_SGML.replacen("</STMTTRN>\n", "", 1)).unwrap();
        assert_eq!(f.statements[0].txns.len(), 1);
        assert_eq!(f.problems.len(), 1);
        assert_eq!(f.problems[0].fitid, "20231019123456");
        assert!(f.statements[0].balance.is_some());
        // The last row's end is missing: the balance after it is read.
        let f = parse(&CREDITLINE_SGML.replace("<MEMO>meter 12\n</STMTTRN>", "<MEMO>meter 12"))
            .unwrap();
        assert_eq!(f.problems[0].fitid, "20231018654321");
        assert!(f.statements[0].balance.is_some());

        let f = parse(&CREDITLINE_SGML.replace("<BALAMT>-512.30", "<BALAMT>n/a")).unwrap();
        assert_eq!(f.statements[0].balance, None);
        assert_eq!(f.statements[0].txns.len(), 2);
        assert!(f.problems[0].message.contains("n/a"));

        // Cut off in the middle.
        let cut = &CREDITLINE_SGML[..CREDITLINE_SGML.find("<MEMO>").unwrap()];
        let e = parse(cut).unwrap_err();
        assert!(e.contains("cut off"), "{e}");
    }

    /// FA-34: the time grows with the file, not with its square.
    #[test]
    fn unmatched_tags_and_ampersands_are_read_in_one_pass() {
        let started = std::time::Instant::now();
        let many = "<STMTTRN>".repeat(200_000) + &"</PAYEE>".repeat(200_000);
        assert!(parse(&format!("<OFX>{many}</OFX>")).is_err());
        assert_eq!(entities(&"&".repeat(800_000)).len(), 800_000);
        assert!(started.elapsed().as_secs() < 20);
    }
}
