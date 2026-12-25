//! OFX and QFX bank and card downloads (MIG-207): OFX 1.x (SGML, leaf
//! elements left unclosed) and 2.x (XML). Only what the import needs is
//! read: each statement's account, its transactions, and its ledger
//! balance. Times and time zones are dropped; a transaction is dated by
//! the day the bank wrote.
//!
//! Signs are the bank's: a card charge is negative and a payment
//! positive, as in Kansha's register of a liability account; a bank
//! withdrawal is negative and a deposit positive.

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

/// A transaction that could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfxProblem {
    pub fitid: String,
    pub message: String,
}

/// What a file holds.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OfxFile {
    pub statements: Vec<OfxStatement>,
    pub problems: Vec<OfxProblem>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Token {
    Open(String),
    Close(String),
    Leaf(String, String),
}

/// Element names upper-cased; leaf values trimmed with entities decoded.
/// Each with the byte offset of its `<` in `text`.
pub(super) fn tokens(text: &str) -> Vec<(usize, Token)> {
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
            if value.is_empty() {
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
        let decoded = tail.find(';').filter(|&j| j <= 10).and_then(|j| {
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
    t.parse::<Money>().map_err(|_| bad())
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
}

/// Read a download. A file with no statement is an error; a transaction
/// that cannot be read is a problem, the rest still read.
pub fn parse(text: &str) -> Result<OfxFile, String> {
    let start = text
        .find("<OFX>")
        .or_else(|| text.find("<ofx>"))
        .ok_or("not an OFX file (no <OFX>)")?;
    let mut file = OfxFile::default();
    let mut stack: Vec<String> = Vec::new();
    let mut bank_ids = (String::new(), String::new(), String::new()); // FID, INTU.BID, ORG
    let mut stmt: Option<OfxStatement> = None;
    let mut bank_id = String::new();
    let mut txn: Option<TxnFields> = None;
    let mut bal = (String::new(), String::new());

    for (_, t) in tokens(&text[start..]) {
        match t {
            Token::Open(name) => {
                match name.as_str() {
                    "STMTRS" | "CCSTMTRS" => {
                        stmt = Some(OfxStatement {
                            card: name == "CCSTMTRS",
                            ..OfxStatement::default()
                        });
                        bank_id.clear();
                    }
                    "STMTTRN" => txn = Some(TxnFields::default()),
                    "LEDGERBAL" => bal = (String::new(), String::new()),
                    _ => {}
                }
                stack.push(name);
            }
            Token::Close(name) => {
                // A close tag of a leaf (OFX 2.x) is not on the stack.
                let Some(at) = stack.iter().rposition(|s| *s == name) else {
                    continue;
                };
                stack.truncate(at);
                match name.as_str() {
                    "STMTTRN" => {
                        if let (Some(f), Some(s)) = (txn.take(), stmt.as_mut()) {
                            match (date(&f.dtposted), amount(&f.trnamt)) {
                                (Ok(date), Ok(amount)) => s.txns.push(OfxTxn {
                                    fitid: f.fitid,
                                    trntype: f.trntype,
                                    date,
                                    amount,
                                    name: f.name,
                                    memo: f.memo,
                                    checknum: f.checknum,
                                }),
                                (Err(e), _) | (_, Err(e)) => file.problems.push(OfxProblem {
                                    fitid: f.fitid,
                                    message: e,
                                }),
                            }
                        }
                    }
                    "LEDGERBAL" => {
                        if let Some(s) = stmt.as_mut()
                            && let (Ok(a), Ok(d)) = (amount(&bal.0), date(&bal.1))
                        {
                            s.balance = Some((a, d));
                        }
                    }
                    "STMTRS" | "CCSTMTRS" => {
                        if let Some(mut s) = stmt.take() {
                            if s.card && s.acct_type.is_empty() {
                                s.acct_type = "CREDITCARD".into();
                            }
                            let (fid, bid, org) = &bank_ids;
                            s.bank = [fid, bid, &bank_id, org]
                                .into_iter()
                                .find(|v| !v.is_empty())
                                .cloned()
                                .unwrap_or_default();
                            file.statements.push(s);
                        }
                    }
                    _ => {}
                }
            }
            Token::Leaf(name, value) => {
                let parent = stack.last().map_or("", String::as_str);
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
                        if let Some(s) = stmt.as_mut() {
                            match (parent, name.as_str()) {
                                ("BANKACCTFROM" | "CCACCTFROM", "ACCTID") => s.acct_id = value,
                                ("BANKACCTFROM", "ACCTTYPE") => s.acct_type = value,
                                ("BANKACCTFROM", "BANKID") => bank_id = value,
                                (_, "CURDEF") => s.currency = value,
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
    }
    if file.statements.is_empty() {
        if text.to_ascii_uppercase().contains("<INVSTMTRS>") {
            return Err(
                "the file holds no bank or card statement: it is an investment \
                        download; use File > Import > Vanguard or Fidelity… instead"
                    .into(),
            );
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
<CCSTMTRS><CURDEF>USD<CCACCTFROM><ACCTID>290421826-5063</CCACCTFROM>\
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
<BANKID>83920175\n<ACCTID>XXXXXXXXXXXX5652\n<ACCTTYPE>CREDITLINE\n</BANKACCTFROM>\n\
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
        assert_eq!(s.acct_id, "290421826-5063");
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
        assert_eq!(s.bank, "83920175");
        assert_eq!(s.last4(), "5652");
        assert_eq!(s.key(), "83920175|XXXXXXXXXXXX5652");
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
}
