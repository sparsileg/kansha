//! OFX and QFX investment downloads (MIG-208, #109): an investment
//! statement's account, transactions, positions and cash, and the
//! securities they name. OFX 1.x (SGML) and 2.x (XML), read with the
//! card reader's tokens. Numbers are kept as decimals; the import rounds
//! them. Times and time zones are dropped.
//!
//! Signs are the broker's: a purchase's `TOTAL` is negative, a sale's
//! positive; `UNITS` are negative for shares sold.

use std::collections::HashMap;

use rust_decimal::Decimal;

use super::ofx::{Groups, Token, date, foreign, tokens};
use crate::date::Date;

/// One transaction of `INVTRANLIST`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InvTxn {
    /// 1-based line of the transaction's opening tag.
    pub line: usize,
    /// Its aggregate: `BUYMF`, `SELLSTOCK`, `REINVEST`, `INCOME`,
    /// `INVBANKTRAN`, `TRANSFER`, ….
    pub kind: String,
    pub fitid: String,
    /// `DTTRADE`; `DTPOSTED` for a bank transaction.
    pub trade: Option<Date>,
    pub settle: Option<Date>,
    pub memo: String,
    /// `SECID`'s `UNIQUEID` (a CUSIP, usually).
    pub secid: Option<String>,
    pub units: Option<Decimal>,
    pub unit_price: Option<Decimal>,
    pub commission: Decimal,
    pub fees: Decimal,
    pub load: Decimal,
    pub withholding: Decimal,
    /// `TOTAL`; `TRNAMT` for a bank transaction.
    pub total: Option<Decimal>,
    /// `INCOMETYPE`: `DIV`, `INTEREST`, `CGLONG`, `CGSHORT`, `MISC`.
    pub income_type: String,
    /// `TFERACTION`: `IN` or `OUT`.
    pub tferaction: String,
    pub avg_cost_basis: Option<Decimal>,
    /// A bank transaction's `NAME`.
    pub name: String,
}

/// One position of `INVPOSLIST`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InvPosition {
    pub line: usize,
    pub secid: String,
    pub units: Decimal,
    pub unit_price: Option<Decimal>,
}

/// The largest number read, either way: far above any real one, and
/// small enough that products and sums of a file's numbers stay in
/// range.
const LARGEST: Decimal = Decimal::from_parts(0xD4A5_1000, 0xE8, 0, false, 0); // 10^12

/// One account's statement (`INVSTMTRS`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InvStatement {
    pub broker: String,
    pub acct_id: String,
    pub currency: String,
    /// `DTASOF`: the day the positions and the cash are of.
    pub as_of: Option<Date>,
    pub txns: Vec<InvTxn>,
    pub positions: Vec<InvPosition>,
    /// `INVBAL`'s `AVAILCASH`.
    pub cash: Option<Decimal>,
    pub cash_line: usize,
}

impl InvStatement {
    /// The key a FITID is kept under: broker and account.
    pub fn key(&self) -> String {
        format!("{}|{}", self.broker, self.acct_id)
    }
}

/// A security of `SECLIST`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InvSecurity {
    pub name: String,
    pub ticker: String,
}

impl InvSecurity {
    /// How good the ticker is: 2 a real one, 1 only the security's
    /// `id` again, 0 none.
    fn ticker_rank(&self, id: &str) -> u8 {
        match self.ticker.as_str() {
            "" => 0,
            t if t.eq_ignore_ascii_case(id) => 1,
            _ => 2,
        }
    }
}

/// Something in the file that could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvProblem {
    pub line: usize,
    pub account: String,
    pub message: String,
}

/// What a file holds.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InvFile {
    pub statements: Vec<InvStatement>,
    /// By `UNIQUEID`.
    pub securities: HashMap<String, InvSecurity>,
    pub problems: Vec<InvProblem>,
}

/// The transaction aggregates of `INVTRANLIST`.
const TXNS: [&str; 21] = [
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
];

const POSITIONS: [&str; 5] = ["POSDEBT", "POSMF", "POSOPT", "POSOTHER", "POSSTOCK"];

/// Whether a file is an OFX or QFX download, by its header or root.
pub fn is_ofx(text: &str) -> bool {
    let head: String = text
        .chars()
        .take(4096)
        .collect::<String>()
        .to_ascii_uppercase();
    head.contains("OFXHEADER") || head.contains("<OFX>")
}

/// `-12.34`, `+5`, `.5`, `12,34` (comma as the decimal point).
pub fn decimal(s: &str) -> Result<Decimal, String> {
    let mut t: String = s.trim().trim_start_matches('+').to_string();
    if t.contains(',') && !t.contains('.') {
        t = t.replace(',', ".");
    }
    if t.starts_with('.') {
        t.insert(0, '0');
    } else if let Some(r) = t.strip_prefix("-.") {
        t = format!("-0.{r}");
    }
    let d = t
        .parse::<Decimal>()
        .map_err(|_| format!("“{s}” is not a number"))?;
    if d.abs() > LARGEST {
        return Err(format!("“{s}” is too large"));
    }
    Ok(d)
}

/// What was being read when the statement or the file ended, and what
/// could not be read in it.
#[derive(Default)]
struct Reading {
    txn: Option<InvTxn>,
    pos: Option<InvPosition>,
    bad: Vec<(usize, String)>,
    /// The currency a transaction or position says it is in.
    foreign: Option<String>,
}

impl Reading {
    /// The transaction, if all of it could be read; else its problems go
    /// to `s`'s.
    fn end_txn(&mut self, s: &mut InvStatement, problems: &mut Vec<InvProblem>) {
        let Some(t) = self.txn.take() else { return };
        if let Some(c) = self.foreign.take() {
            let m = format!("{} {} is in {c}, not US dollars", t.kind, t.fitid);
            self.bad.push((t.line, m));
        }
        if t.trade.is_none() && self.bad.is_empty() {
            self.bad
                .push((t.line, format!("{} {} has no date", t.kind, t.fitid)));
        }
        if self.bad.is_empty() {
            s.txns.push(t);
        }
        self.report(s, problems);
    }

    fn end_position(&mut self, s: &mut InvStatement, problems: &mut Vec<InvProblem>) {
        let Some(p) = self.pos.take() else { return };
        if let Some(c) = self.foreign.take() {
            self.bad
                .push((p.line, format!("a position is in {c}, not US dollars")));
        }
        if p.secid.is_empty() {
            self.bad
                .push((p.line, "a position names no security (UNIQUEID)".into()));
        }
        if self.bad.is_empty() {
            s.positions.push(p);
        }
        self.report(s, problems);
    }

    /// A transaction or position whose end is missing: listed, not
    /// guessed at.
    fn cut_off(&mut self, s: Option<&mut InvStatement>, problems: &mut Vec<InvProblem>) {
        self.foreign = None;
        if let Some(t) = self.txn.take() {
            let m = format!("the end of {} {} is missing", t.kind, t.fitid);
            self.bad.push((t.line, m));
        }
        if let Some(p) = self.pos.take() {
            self.bad
                .push((p.line, "the end of a position is missing".into()));
        }
        if let Some(s) = s {
            self.report(s, problems);
        }
    }

    fn report(&mut self, s: &InvStatement, problems: &mut Vec<InvProblem>) {
        for (line, message) in self.bad.drain(..) {
            problems.push(InvProblem {
                line,
                account: s.acct_id.clone(),
                message,
            });
        }
    }
}

/// Why the whole of a statement is refused, if it is.
fn refused(s: &InvStatement) -> Option<String> {
    if let Some(c) = foreign(&s.currency) {
        return Some(format!(
            "the statement for account {} is in {c}; Kansha keeps US dollars only, so it is not imported",
            s.acct_id
        ));
    }
    s.acct_id
        .trim()
        .is_empty()
        .then(|| "a statement has no account number, so it is not imported".into())
}

/// Read an investment download. A file with no investment statement to
/// import is an error; a transaction or a position that cannot be read,
/// or that never ends, is a problem, the rest still read. So is a
/// statement in another currency, with no account number, or cut off,
/// when the file holds others.
pub fn parse(text: &str) -> Result<InvFile, String> {
    let start = text
        .find("<OFX>")
        .or_else(|| text.find("<ofx>"))
        .ok_or("not an OFX file (no <OFX>)")?;
    let mut file = InvFile::default();
    let mut groups = Groups::default();
    let mut stmt: Option<(usize, InvStatement)> = None;
    let mut reading = Reading::default();
    let mut sec: Option<(String, InvSecurity)> = None;
    // The line of the tag being read: tags come in the file's order.
    let bytes = text.as_bytes();
    let (mut line, mut counted) = (1, 0);

    fn cut_statement(at: usize, s: InvStatement) -> InvProblem {
        InvProblem {
            line: at,
            message: "the statement is cut off, so it is not imported".into(),
            account: s.acct_id,
        }
    }

    for (at, t) in tokens(&text[start..]) {
        let at = start + at;
        line += bytes[counted..at].iter().filter(|&&b| b == b'\n').count();
        counted = at;
        match t {
            Token::Open(name) => {
                match name.as_str() {
                    "INVSTMTRS" => {
                        reading.cut_off(stmt.as_mut().map(|s| &mut s.1), &mut file.problems);
                        file.problems
                            .extend(stmt.take().map(|(l, s)| cut_statement(l, s)));
                        stmt = Some((line, InvStatement::default()));
                    }
                    n if TXNS.contains(&n) && groups.contains("INVTRANLIST") => {
                        // Inside another one: that one's end is missing.
                        reading.cut_off(stmt.as_mut().map(|s| &mut s.1), &mut file.problems);
                        reading.txn = Some(InvTxn {
                            line,
                            kind: name.clone(),
                            ..InvTxn::default()
                        });
                    }
                    n if POSITIONS.contains(&n) && groups.contains("INVPOSLIST") => {
                        reading.cut_off(stmt.as_mut().map(|s| &mut s.1), &mut file.problems);
                        reading.pos = Some(InvPosition {
                            line,
                            ..InvPosition::default()
                        });
                    }
                    "SECINFO" => sec = Some((String::new(), InvSecurity::default())),
                    _ => {}
                }
                groups.push(name);
            }
            Token::Close(name) => {
                // A close tag of a leaf (OFX 2.x) is not open.
                if !groups.close(&name) {
                    continue;
                }
                let n = name.as_str();
                let s = stmt.as_mut().map(|s| &mut s.1);
                if reading.txn.as_ref().is_some_and(|t| t.kind == n) {
                    if let Some(s) = s {
                        reading.end_txn(s, &mut file.problems);
                    }
                } else if POSITIONS.contains(&n) {
                    if let Some(s) = s {
                        reading.end_position(s, &mut file.problems);
                    }
                } else if n == "INVTRANLIST" || n == "INVPOSLIST" {
                    reading.cut_off(s, &mut file.problems);
                } else if n == "SECINFO" {
                    if let Some((id, info)) = sec.take()
                        && !id.is_empty()
                    {
                        // Vanguard lists a fund again for one transaction,
                        // its id for ticker: that never replaces a real one.
                        let known = file.securities.get(&id).map(|k| k.ticker_rank(&id));
                        if known.is_none_or(|k| info.ticker_rank(&id) >= k) {
                            file.securities.insert(id, info);
                        }
                    }
                } else if n == "INVSTMTRS" {
                    reading.cut_off(s, &mut file.problems);
                    if let Some((l, s)) = stmt.take() {
                        match refused(&s) {
                            Some(message) => {
                                // Its rows' problems do not matter then.
                                file.problems.retain(|p| p.account != s.acct_id);
                                file.problems.push(InvProblem {
                                    line: l,
                                    account: s.acct_id,
                                    message,
                                });
                            }
                            None => file.statements.push(s),
                        }
                    }
                }
            }
            Token::Leaf(name, value) => {
                let parent = groups.parent();
                let Reading {
                    txn,
                    pos,
                    bad,
                    foreign: other,
                } = &mut reading;
                if (parent, name.as_str()) == ("CURRENCY", "CURSYM") {
                    *other = foreign(&value);
                    continue;
                }
                let mut num = |v: &str| match decimal(v) {
                    Ok(d) => Some(d),
                    Err(e) => {
                        bad.push((line, format!("{name}: {e}")));
                        None
                    }
                };
                if let Some(t) = txn.as_mut() {
                    match (parent, name.as_str()) {
                        (_, "FITID") => t.fitid = value,
                        (_, "DTTRADE" | "DTPOSTED") => match date(&value) {
                            Ok(d) => t.trade = Some(d),
                            Err(e) => bad.push((line, e)),
                        },
                        (_, "DTSETTLE") => t.settle = date(&value).ok(),
                        (_, "MEMO") => t.memo = value,
                        (_, "NAME") => t.name = value,
                        ("SECID", "UNIQUEID") => t.secid = Some(value),
                        (_, "UNITS") => t.units = num(&value),
                        (_, "UNITPRICE") => t.unit_price = num(&value),
                        (_, "COMMISSION") => t.commission = num(&value).unwrap_or_default(),
                        (_, "FEES") => t.fees = num(&value).unwrap_or_default(),
                        (_, "LOAD") => t.load = num(&value).unwrap_or_default(),
                        (_, "WITHHOLDING") => t.withholding = num(&value).unwrap_or_default(),
                        (_, "TOTAL" | "TRNAMT") => t.total = num(&value),
                        (_, "INCOMETYPE") => t.income_type = value.to_ascii_uppercase(),
                        (_, "TFERACTION") => t.tferaction = value.to_ascii_uppercase(),
                        (_, "AVGCOSTBASIS") => t.avg_cost_basis = num(&value),
                        _ => {}
                    }
                    continue;
                }
                if let Some(p) = pos.as_mut() {
                    match (parent, name.as_str()) {
                        ("SECID", "UNIQUEID") => p.secid = value,
                        (_, "UNITS") => p.units = num(&value).unwrap_or_default(),
                        (_, "UNITPRICE") => p.unit_price = num(&value),
                        _ => {}
                    }
                    continue;
                }
                if let Some((id, info)) = sec.as_mut() {
                    match (parent, name.as_str()) {
                        ("SECID", "UNIQUEID") => *id = value,
                        (_, "SECNAME") => info.name = value,
                        (_, "TICKER") => info.ticker = value.to_ascii_uppercase(),
                        _ => {}
                    }
                    continue;
                }
                if let Some((_, s)) = stmt.as_mut() {
                    match (parent, name.as_str()) {
                        ("INVACCTFROM", "BROKERID") => s.broker = value,
                        ("INVACCTFROM", "ACCTID") => s.acct_id = value,
                        ("INVSTMTRS", "CURDEF") => s.currency = value,
                        ("INVSTMTRS", "DTASOF") => s.as_of = date(&value).ok(),
                        ("INVBAL", "AVAILCASH") => {
                            s.cash = num(&value);
                            s.cash_line = line;
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    reading.cut_off(stmt.as_mut().map(|s| &mut s.1), &mut file.problems);
    file.problems
        .extend(stmt.take().map(|(l, s)| cut_statement(l, s)));
    if file.statements.is_empty() {
        let up = text.to_ascii_uppercase();
        if up.contains("<CCSTMTRS>") || up.contains("<STMTRS>") {
            return Err(
                "the file holds no investment statement: it is a bank or card \
                        download; use File > Import > Bank or Card (OFX/QFX)… instead"
                    .into(),
            );
        }
        // Every statement was refused: say why.
        let why: Vec<String> = file
            .problems
            .into_iter()
            .map(|p| format!("line {}: {}", p.line, p.message))
            .collect();
        if !why.is_empty() {
            return Err(why.join("; "));
        }
        return Err("the file holds no investment statement".into());
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    const SGML: &str = "OFXHEADER:100\r\nDATA:OFXSGML\r\nVERSION:102\r\n\r\n<OFX>
<SIGNONMSGSRSV1><SONRS><STATUS><CODE>0<SEVERITY>INFO</STATUS><DTSERVER>20260105</SONRS></SIGNONMSGSRSV1>
<INVSTMTMSGSRSV1><INVSTMTTRNRS><TRNUID>1<STATUS><CODE>0<SEVERITY>INFO</STATUS>
<INVSTMTRS><DTASOF>20260105<CURDEF>USD
<INVACCTFROM><BROKERID>broker.example<ACCTID>11112222</INVACCTFROM>
<INVTRANLIST><DTSTART>20260101<DTEND>20260105
<BUYMF><INVBUY><INVTRAN><FITID>A1<DTTRADE>20260102<DTSETTLE>20260103<MEMO>Buy</INVTRAN>
<SECID><UNIQUEID>000000001<UNIQUEIDTYPE>CUSIP</SECID>
<UNITS>10.5<UNITPRICE>100.123<COMMISSION>0<TOTAL>-1051.29<SUBACCTSEC>CASH<SUBACCTFUND>CASH</INVBUY>
<BUYTYPE>BUY</BUYMF>
<REINVEST><INVTRAN><FITID>A2<DTTRADE>20260104</INVTRAN>
<SECID><UNIQUEID>000000001<UNIQUEIDTYPE>CUSIP</SECID><INCOMETYPE>DIV
<TOTAL>-12.50<UNITS>.125<UNITPRICE>100<SUBACCTSEC>CASH</REINVEST>
<INVBANKTRAN><STMTTRN><TRNTYPE>CREDIT<DTPOSTED>20260102<TRNAMT>1051.29<FITID>A3<NAME>Deposit</STMTTRN>
<SUBACCTFUND>CASH</INVBANKTRAN>
</INVTRANLIST>
<INVPOSLIST><POSMF><INVPOS><SECID><UNIQUEID>000000001<UNIQUEIDTYPE>CUSIP</SECID>
<HELDINACCT>CASH<POSTYPE>LONG<UNITS>10.625<UNITPRICE>101<MKTVAL>1073.13<DTPRICEASOF>20260105</INVPOS></POSMF>
</INVPOSLIST>
<INVBAL><AVAILCASH>0.00<MARGINBALANCE>0<SHORTBALANCE>0</INVBAL>
</INVSTMTRS></INVSTMTTRNRS></INVSTMTMSGSRSV1>
<SECLISTMSGSRSV1><SECLIST><MFINFO><SECINFO><SECID><UNIQUEID>000000001<UNIQUEIDTYPE>CUSIP</SECID>
<SECNAME>Example Index Fund &amp; Co<TICKER>exmpx</SECINFO></MFINFO></SECLIST></SECLISTMSGSRSV1>
</OFX>";

    #[test]
    fn reads_an_investment_statement_in_sgml() {
        assert!(is_ofx(SGML));
        let f = parse(SGML).unwrap();
        assert!(f.problems.is_empty(), "{:?}", f.problems);
        let s = &f.statements[0];
        assert_eq!(s.key(), "broker.example|11112222");
        assert_eq!(s.currency, "USD");
        assert_eq!(s.txns.len(), 3);
        let buy = &s.txns[0];
        assert_eq!(buy.kind, "BUYMF");
        assert_eq!(buy.fitid, "A1");
        assert_eq!(buy.trade, Some("2026-01-02".parse().unwrap()));
        assert_eq!(buy.settle, Some("2026-01-03".parse().unwrap()));
        assert_eq!(buy.secid.as_deref(), Some("000000001"));
        assert_eq!(buy.units, Some(dec("10.5")));
        assert_eq!(buy.unit_price, Some(dec("100.123")));
        assert_eq!(buy.total, Some(dec("-1051.29")));
        assert_eq!(buy.line, 11);
        let re = &s.txns[1];
        assert_eq!(
            (re.kind.as_str(), re.income_type.as_str()),
            ("REINVEST", "DIV")
        );
        assert_eq!(re.units, Some(dec("0.125")));
        let bank = &s.txns[2];
        assert_eq!(bank.kind, "INVBANKTRAN");
        assert_eq!(bank.fitid, "A3");
        assert_eq!(bank.total, Some(dec("1051.29")));
        assert_eq!(bank.secid, None);
        assert_eq!(s.positions.len(), 1);
        assert_eq!(s.positions[0].units, dec("10.625"));
        assert_eq!(s.cash, Some(dec("0")));
        let info = &f.securities["000000001"];
        assert_eq!(info.name, "Example Index Fund & Co");
        assert_eq!(info.ticker, "EXMPX");
    }

    #[test]
    fn a_real_ticker_wins_over_the_id_when_a_security_is_listed_twice() {
        let entry = |ticker: &str| {
            format!(
                "<MFINFO><SECINFO><SECID><UNIQUEID>00000000x<UNIQUEIDTYPE>CUSIP</SECID>\
                 <SECNAME>Example{ticker}</SECINFO></MFINFO>"
            )
        };
        let ticker = |entries: &[&str]| {
            let list: String = entries.iter().map(|t| entry(t)).collect();
            let text = format!(
                "<OFX><INVSTMTRS><INVACCTFROM><ACCTID>1</INVACCTFROM></INVSTMTRS><SECLISTMSGSRSV1><SECLIST>{list}</SECLIST></SECLISTMSGSRSV1></OFX>"
            );
            parse(&text).unwrap().securities["00000000x"].ticker.clone()
        };
        let (real, id, none) = ("<TICKER>EXMPX", "<TICKER>00000000X", "");
        assert_eq!(ticker(&[real, id]), "EXMPX");
        assert_eq!(ticker(&[id, real]), "EXMPX");
        assert_eq!(ticker(&[real, none]), "EXMPX");
        assert_eq!(ticker(&[none, real]), "EXMPX");
        // Listed only by its id, it keeps it.
        assert_eq!(ticker(&[id]), "00000000X");
        assert_eq!(ticker(&[id, none]), "00000000X");
        // Two real tickers: the last.
        assert_eq!(ticker(&[real, "<TICKER>EXNEW"]), "EXNEW");
    }

    #[test]
    fn reads_xml_with_closed_leaves() {
        let xml = r#"<?xml version="1.0"?><?OFX OFXHEADER="200" VERSION="220"?>
<OFX><INVSTMTMSGSRSV1><INVSTMTTRNRS><INVSTMTRS><CURDEF>USD</CURDEF>
<INVACCTFROM><BROKERID>b</BROKERID><ACCTID>9</ACCTID></INVACCTFROM>
<INVTRANLIST>
<SELLSTOCK><INVSELL><INVTRAN><FITID>S1</FITID><DTTRADE>20260210120000.000[-5:EST]</DTTRADE></INVTRAN>
<SECID><UNIQUEID>X</UNIQUEID><UNIQUEIDTYPE>CUSIP</UNIQUEIDTYPE></SECID>
<UNITS>-3</UNITS><UNITPRICE>50</UNITPRICE><COMMISSION>1.00</COMMISSION><WITHHOLDING>4.50</WITHHOLDING>
<TOTAL>149.00</TOTAL></INVSELL><SELLTYPE>SELL</SELLTYPE></SELLSTOCK>
<TRANSFER><INVTRAN><FITID>T1</FITID><DTTRADE>20260211</DTTRADE></INVTRAN>
<SECID><UNIQUEID>X</UNIQUEID></SECID><TFERACTION>out</TFERACTION><UNITS>-1</UNITS></TRANSFER>
</INVTRANLIST></INVSTMTRS></INVSTMTTRNRS></INVSTMTMSGSRSV1></OFX>"#;
        let f = parse(xml).unwrap();
        let s = &f.statements[0];
        assert_eq!(s.key(), "b|9");
        let sell = &s.txns[0];
        assert_eq!(sell.trade, Some("2026-02-10".parse().unwrap()));
        assert_eq!(sell.commission, dec("1"));
        assert_eq!(sell.withholding, dec("4.5"));
        assert_eq!(sell.units, Some(dec("-3")));
        assert_eq!(s.txns[1].tferaction, "OUT");
    }

    #[test]
    fn a_bad_value_is_a_problem_and_a_card_file_is_refused() {
        let text = SGML.replace("<UNITS>10.5", "<UNITS>ten");
        let f = parse(&text).unwrap();
        assert_eq!(f.problems.len(), 1);
        assert_eq!(f.problems[0].line, 13);
        assert_eq!(f.problems[0].account, "11112222");
        assert!(f.problems[0].message.contains("ten"));
        let card = "<OFX><CREDITCARDMSGSRSV1><CCSTMTTRNRS><CCSTMTRS></CCSTMTRS></CCSTMTTRNRS></CREDITCARDMSGSRSV1></OFX>";
        let e = parse(card).unwrap_err();
        assert!(e.contains("no investment statement"), "{e}");
        assert!(e.contains("Bank or Card"), "{e}");
        assert!(!is_ofx("Account Number,Trade Date"));
    }

    #[test]
    fn decimals() {
        assert_eq!(decimal("+5").unwrap(), dec("5"));
        assert_eq!(decimal("-.5").unwrap(), dec("-0.5"));
        assert_eq!(decimal("12,34").unwrap(), dec("12.34"));
        assert!(decimal("x").is_err());
    }

    /// FA-30: another currency, for the statement, a row, or a position.
    #[test]
    fn another_currency_is_refused_by_name() {
        let e = parse(&SGML.replace("<CURDEF>USD", "<CURDEF>EUR")).unwrap_err();
        assert!(e.contains("11112222") && e.contains("EUR"), "{e}");
        let money = "<CURRENCY><CURRATE>1.1<CURSYM>GBP</CURRENCY>";
        let f = parse(&SGML.replace(
            "<SUBACCTSEC>CASH</REINVEST>",
            &format!("{money}</REINVEST>"),
        ))
        .unwrap();
        assert_eq!(f.statements[0].txns.len(), 2);
        assert!(f.problems[0].message.contains("GBP"), "{:?}", f.problems);
        let f = parse(&SGML.replace(
            "<DTPRICEASOF>20260105",
            &format!("<DTPRICEASOF>20260105{money}"),
        ))
        .unwrap();
        assert!(f.statements[0].positions.is_empty());
        assert!(f.problems[0].message.contains("GBP"));
    }

    /// FA-31, FA-32: an empty field is not a group; what is left out is
    /// listed.
    #[test]
    fn what_cannot_be_read_is_listed_and_empty_fields_are_passed_over() {
        let f = parse(&SGML.replace("<UNITS>10.5", "<X.EMPTY>\n<UNITS>10.5")).unwrap();
        assert_eq!(f.statements[0].txns[0].units, Some(dec("10.5")));

        // No end of the first transaction.
        let f = parse(&SGML.replace("<BUYTYPE>BUY</BUYMF>", "<BUYTYPE>BUY")).unwrap();
        assert_eq!(f.statements[0].txns.len(), 2);
        assert_eq!((f.problems.len(), f.problems[0].line), (1, 11));
        assert!(f.problems[0].message.contains("BUYMF A1"));

        // A position without its security.
        let text = SGML.replace(
            "<INVPOS><SECID><UNIQUEID>000000001",
            "<INVPOS><SECID><UNIQUEID>",
        );
        let f = parse(&text).unwrap();
        assert!(f.statements[0].positions.is_empty());
        assert!(f.problems[0].message.contains("no security"));

        // A bad value leaves its whole row out, not the value alone.
        let f = parse(&SGML.replace("<COMMISSION>0", "<COMMISSION>x")).unwrap();
        assert_eq!(f.statements[0].txns.len(), 2);

        let e = parse(&SGML.replace("<ACCTID>11112222", "<ACCTID>")).unwrap_err();
        assert!(e.contains("no account number"), "{e}");
        let e = parse(&SGML[..SGML.find("<INVPOSLIST>").unwrap()]).unwrap_err();
        assert!(e.contains("cut off"), "{e}");
    }

    /// FA-33: numbers no download holds are not multiplied together.
    #[test]
    fn a_number_out_of_range_is_not_read() {
        assert_eq!(decimal("1000000000000").unwrap(), LARGEST);
        assert!(decimal("1000000000001").is_err());
        assert!(decimal("-79228162514264337593543950335").is_err());
    }
}
