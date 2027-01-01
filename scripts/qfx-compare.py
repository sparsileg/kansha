#!/usr/bin/env python3
"""Compare a broker's QFX (investment OFX) with its CSV of the same
dates, printing only their shape (#109).

    just qfx-compare FILE.qfx [MORE.qfx ...] FILE.csv [MORE.csv ...]

Made to decide whether Kansha should read Vanguard's QFX instead of,
or beside, its transaction CSV (MIG-205), without anyone but you
seeing the files. Run it on your own machine. A file is taken as QFX
when it holds "<OFX>", else as CSV.

What it prints:
- QFX: the sections present (positions, securities, balances), each
  transaction type with a count, the fields each type fills in, enum
  values (INCOMETYPE, TRNTYPE, SUBACCTSEC, ...), FITID coverage.
- CSV: its columns, each Transaction Type with a count, and how often
  each column is filled.
- Both: rows paired by account, trade date and amount (then by
  amount within 5 days), as a table of QFX type against CSV type, and
  what is left unpaired on each side; for pairs, whether shares,
  price and settlement date agree.

What it never prints: names, descriptions, memos, account numbers,
CUSIPs, tickers, amounts, shares or dates. Accounts are "Account A",
"Account B", ... (matched across files by their last four digits);
dates appear only as spans and differences in days. CSV transaction
types and OFX enum values are printed only when they are on the lists
below, else as "other"; a Fidelity action is cut to the list's words,
which come before the fund's name. Before printing, it checks its own
output against every value read from the files and blanks any line that
holds one (four or more characters), saying so on stderr.
"""

import csv
import io
import re
import sys
from collections import Counter, defaultdict
from datetime import date
from decimal import Decimal, InvalidOperation

ENUMS = {
    "INCOMETYPE", "TRNTYPE", "SUBACCTSEC", "SUBACCTFUND", "SUBACCTFROM",
    "SUBACCTTO", "BUYTYPE", "SELLTYPE", "TFERACTION", "POSTYPE",
    "OPTACTION", "UNIQUEIDTYPE", "HELDINACCT", "INV401KSOURCE",
    "SELLREASON", "RELTYPE", "CURDEF", "MFTYPE", "STOCKTYPE",
}
# The values OFX itself defines for those fields.
ENUM_VALUES = set("""
CGLONG CGSHORT DIV INTEREST MISC
CREDIT DEBIT INT FEE SRVCHG DEP ATM POS XFER CHECK PAYMENT CASH
DIRECTDEP DIRECTDEBIT REPEATPMT HOLD OTHER
MARGIN SHORT LONG BUY BUYTOCOVER SELL SELLSHORT IN OUT
EXERCISE ASSIGN EXPIRE CUSIP ISIN SEDOL
PRETAX AFTERTAX MATCH PROFITSHARING ROLLOVER OTHERVEST OTHERNONVEST
CALL TENDER MATURITY SELLSHARES SPREAD STRADDLE NONE
OPENEND CLOSEEND COMMON PREFERRED CONVERTIBLE USD
""".split())
# Vanguard's transaction types, whole.
CSV_TYPES = {
    "buy", "buy (exchange)", "sell", "sell (exchange)", "dividend",
    "reinvestment", "reinvestment (lt gain)", "reinvestment (st gain)",
    "capital gain (lt)", "capital gain (st)", "contribution",
    "withdrawal", "funds received", "sweep in", "sweep out",
    "transfer (incoming)", "transfer (outgoing)", "conversion (incoming)",
    "conversion (outgoing)", "corp action (redemption)", "fee",
    "interest", "tax withheld", "shares received", "rollover",
}
# How Fidelity's actions begin; the fund's name follows.
CSV_ACTIONS = (
    "DIVIDEND RECEIVED", "REINVESTMENT", "YOU SOLD EXCHANGE", "YOU SOLD",
    "YOU BOUGHT EXCHANGE", "YOU BOUGHT", "PURCHASE INTO CORE ACCOUNT",
    "REDEMPTION FROM CORE ACCOUNT", "NORMAL DISTR", "RETURN EXCESS CONTR",
    "TRANSFER OF ASSETS", "ROLLOVER SHARES", "LONG-TERM CAP GAIN",
    "SHORT-TERM CAP GAIN", "INTEREST EARNED", "FOREIGN TAX PAID",
    "FEE CHARGED", "FED TAX W/H", "STATE TAX W/H",
)
LIST_TAGS = {"DTSTART", "DTEND"}

out_lines = []
secrets = set()


def say(line=""):
    out_lines.append(line)


def secret(v):
    """Remember a value read from a file, to keep it out of the output.
    Left out are values under four characters and words of the lists
    above, which say nothing about the user and would blank every line
    that names a type."""
    v = (v or "").strip()
    known = v.upper() in ENUM_VALUES or v.lower() in CSV_TYPES or v.upper() in CSV_ACTIONS
    if len(v) >= 4 and not known:
        secrets.add(v.lower())


def safe(v):
    """An OFX enum value, if OFX defines it."""
    return v if (v or "").strip().upper() in ENUM_VALUES else "(other)"


def csv_type(v):
    """A CSV transaction type or action, if it is a known one: never the
    text after it."""
    v = " ".join((v or "").split())
    if v.lower() in CSV_TYPES:
        return v
    for a in CSV_ACTIONS:
        if v.upper() == a or v.upper().startswith(a + " "):
            return a
    return "(other)"


# --- dates, amounts, accounts ------------------------------------------

def ofx_date(v):
    m = re.match(r"(\d{4})(\d{2})(\d{2})", v or "")
    return date(int(m[1]), int(m[2]), int(m[3])) if m else None


def csv_date(v):
    v = (v or "").strip()
    m = re.match(r"(\d{4})-(\d{1,2})-(\d{1,2})$", v)
    if m:
        return date(int(m[1]), int(m[2]), int(m[3]))
    m = re.match(r"(\d{1,2})/(\d{1,2})/(\d{2,4})$", v)
    if m:
        y = int(m[3])
        return date(y + 2000 if y < 100 else y, int(m[1]), int(m[2]))
    return None


def dec(v):
    v = (v or "").replace(",", "").replace("$", "").strip()
    if v.startswith("(") and v.endswith(")"):
        v = "-" + v[1:-1]
    try:
        return Decimal(v)
    except InvalidOperation:
        return None


def cents(v):
    d = dec(v)
    return None if d is None else abs(d).quantize(Decimal("0.01"))


accounts = {}


def account(number):
    digits = re.sub(r"\D", "", number or "")
    key = digits[-4:] if digits else (number or "?")
    if key not in accounts:
        accounts[key] = "Account " + chr(ord("A") + len(accounts))
    secret(number)
    return accounts[key]


# --- OFX ---------------------------------------------------------------

class Node:
    def __init__(self, tag):
        self.tag, self.kids, self.value = tag, [], None

    def leaves(self, prefix=""):
        for k in self.kids:
            path = prefix + k.tag
            if k.value is not None:
                yield path, k.value
            else:
                yield from k.leaves(path + ".")

    def find(self, tag):
        for k in self.kids:
            if k.tag == tag:
                return k
            f = k.find(tag)
            if f is not None:
                return f
        return None

    def find_all(self, tag):
        for k in self.kids:
            if k.tag == tag:
                yield k
            yield from k.find_all(tag)

    def get(self, tag):
        f = self.find(tag)
        return f.value if f is not None else None


def parse_ofx(text):
    text = text[text.find("<OFX>"):]
    root = Node("ROOT")
    stack = [root]
    for m in re.finditer(r"<(/?)([A-Za-z0-9_.]+)>([^<]*)", text):
        closing, tag, value = m[1], m[2].upper(), m[3].strip()
        if closing:
            if stack[-1].kids and stack[-1].kids[-1].tag == tag and stack[-1].kids[-1].value is not None:
                continue  # XML closing of a leaf
            while len(stack) > 1:
                if stack.pop().tag == tag:
                    break
        elif value:
            n = Node(tag)
            n.value = value
            stack[-1].kids.append(n)
        else:
            n = Node(tag)
            stack[-1].kids.append(n)
            stack.append(n)
    return root


def qfx_rows(root, name):
    rows = []
    say(f"== QFX {name}")
    tops = [k.tag for k in root.find("OFX").kids] if root.find("OFX") else []
    say("  message sets: " + (", ".join(tops) or "(none)"))
    stmts = list(root.find_all("INVSTMTRS"))
    say(f"  investment statements (INVSTMTRS): {len(stmts)}")
    if root.find("STMTRS") or root.find("CCSTMTRS"):
        say("  also bank/card statements: yes")
    for st in stmts:
        acct = account(st.get("ACCTID"))
        say(f"  -- {acct}")
        for p, v in st.leaves():
            if p.rsplit(".", 1)[-1] not in ENUMS:
                secret(v)
        tl = st.find("INVTRANLIST")
        d0, d1 = ofx_date(tl.get("DTSTART")) if tl else None, ofx_date(tl.get("DTEND")) if tl else None
        if d0 and d1:
            say(f"    transaction list span: {(d1 - d0).days} days")
        types, fields, enums, fitids = Counter(), defaultdict(Counter), defaultdict(Counter), []
        for t in (tl.kids if tl else []):
            if t.tag in LIST_TAGS or t.value is not None:
                continue
            ttype = t.tag
            leaves = list(t.leaves())
            if ttype == "INVBANKTRAN":
                trn = dict(leaves).get("STMTTRN.TRNTYPE")
                ttype = f"INVBANKTRAN/{safe(trn)}"
            types[ttype] += 1
            seen = set()
            for p, v in leaves:
                seen.add(p)
                leaf = p.rsplit(".", 1)[-1]
                if leaf in ENUMS:
                    enums[ttype][f"{leaf}={safe(v)}"] += 1
            for p in seen:
                fields[ttype][p] += 1
            f = t.get("FITID")
            fitids.append(f)
            dt = ofx_date(t.get("DTTRADE") or t.get("DTPOSTED"))
            amt = cents(t.get("TOTAL") or t.get("TRNAMT"))
            rows.append({
                "acct": acct, "type": ttype, "date": dt, "amt": amt,
                "units": dec(t.get("UNITS")), "price": dec(t.get("UNITPRICE")),
                "settle": ofx_date(t.get("DTSETTLE")), "fitid": bool(f),
                "id": t.get("UNIQUEID"),
            })
        say(f"    transactions: {sum(types.values())}")
        for ttype, n in types.most_common():
            say(f"    {ttype}: {n}")
            for p, c in sorted(fields[ttype].items()):
                say(f"        {p}: {c}/{n}")
            for e, c in sorted(enums[ttype].items()):
                say(f"        [{e}]: {c}")
        have = [f for f in fitids if f]
        say(f"    FITID: {len(have)}/{len(fitids)} rows, {len(set(have))} distinct")
        pos = st.find("INVPOSLIST")
        if pos:
            pt = Counter(k.tag for k in pos.kids if k.value is None)
            say("    positions (INVPOSLIST): " + ", ".join(f"{t} {n}" for t, n in pt.items()))
            pf = Counter(p for k in pos.kids for p, _ in k.leaves())
            for p, c in sorted(pf.items()):
                say(f"        {p}: {c}")
        else:
            say("    positions (INVPOSLIST): none")
        bal = st.find("INVBAL")
        say("    balances (INVBAL): " + (", ".join(sorted({p for p, _ in bal.leaves()})) if bal else "none"))
        say("    open orders (INVOOLIST): " + ("yes" if st.find("INVOOLIST") else "none"))
    sl = root.find("SECLIST")
    if sl:
        kinds = Counter(k.tag for k in sl.kids if k.value is None)
        say("  securities (SECLIST): " + ", ".join(f"{t} {n}" for t, n in kinds.items()))
        sf, se = Counter(), Counter()
        for k in sl.kids:
            for p, v in k.leaves():
                if p.rsplit(".", 1)[-1] not in ENUMS:
                    secret(v)
                sf[f"{k.tag}.{p}"] += 1
                if p.rsplit(".", 1)[-1] in ENUMS:
                    se[f"{p.rsplit('.', 1)[-1]}={safe(v)}"] += 1
        for p, c in sorted(sf.items()):
            say(f"      {p}: {c}")
        for e, c in sorted(se.items()):
            say(f"      [{e}]: {c}")
    else:
        say("  securities (SECLIST): none")
    for p, v in root.leaves():
        if p.rsplit(".", 1)[-1] not in ENUMS:
            secret(v)
    say()
    return rows


# --- CSV ---------------------------------------------------------------

def csv_rows(text, name):
    rows = []
    say(f"== CSV {name}")
    tables, cur = [], None
    for rec in csv.reader(io.StringIO(text)):
        cells = [c.strip() for c in rec]
        if not any(cells):
            cur = None
            continue
        if "Account Number" in cells and ("Trade Date" in cells or "Symbol" in cells or "Run Date" in cells):
            cur = {"header": [c for c in cells if c], "rows": []}
            tables.append(cur)
            continue
        if cur is not None:
            cur["rows"].append(cells)
        h = cur["header"] if cur else []
        for i, c in enumerate(cells):
            if i < len(h) and h[i] in ("Transaction Type", "Action", "Account Type", "Type"):
                continue
            secret(c)
    for t in tables:
        h = t["header"]
        kind = "transactions" if ("Trade Date" in h or "Run Date" in h) else "holdings"
        say(f"  {kind} table: {len(t['rows'])} rows")
        say("    columns: " + ", ".join(h))
        idx = {c: i for i, c in enumerate(h)}
        col = lambda r, c: r[idx[c]] if c in idx and idx[c] < len(r) else ""
        if kind == "holdings":
            per = Counter(account(col(r, "Account Number")) for r in t["rows"])
            say("    per account: " + ", ".join(f"{a} {n}" for a, n in sorted(per.items())))
            continue
        tcol = "Transaction Type" if "Transaction Type" in idx else "Action"
        types, fill = Counter(), defaultdict(Counter)
        dates = []
        for r in t["rows"]:
            tt = csv_type(col(r, tcol))
            types[tt] += 1
            for c in h:
                if col(r, c):
                    fill[tt][c] += 1
            d = csv_date(col(r, "Trade Date") or col(r, "Run Date"))
            if d:
                dates.append(d)
            rows.append({
                "acct": account(col(r, "Account Number")), "type": tt, "date": d,
                "amt": cents(col(r, "Net Amount") or col(r, "Amount ($)")),
                "units": dec(col(r, "Shares") or col(r, "Quantity")),
                "price": dec(col(r, "Share Price") or col(r, "Price ($)")),
                "settle": csv_date(col(r, "Settlement Date")),
            })
        if dates:
            say(f"    trade date span: {(max(dates) - min(dates)).days} days")
        per = Counter(r["acct"] for r in rows)
        say("    per account: " + ", ".join(f"{a} {n}" for a, n in sorted(per.items())))
        for tt, n in types.most_common():
            say(f"    {tt}: {n}")
            for c in h:
                say(f"        {c}: {fill[tt][c]}/{n}")
    say()
    return rows


# --- pairing -----------------------------------------------------------

def pair(qrows, crows):
    say("== Pairing (account, trade date, amount and shares; then without shares; then within 5 days)")
    qd = [d for d in (r["date"] for r in qrows) if d]
    cd = [d for d in (r["date"] for r in crows) if d]
    if qd and cd:
        say(f"  first date: QFX {(min(qd) - min(cd)).days:+d} days from CSV; "
            f"last date: QFX {(max(qd) - max(cd)).days:+d} days from CSV")
    free = list(range(len(crows)))
    pairs = []
    # Pass 0 also wants the same shares, so a dividend and its
    # reinvestment (same amount) or the two sides of an exchange pair
    # by type, not by chance.
    for pass_ in (0, 1, 2):
        for qi, q in enumerate(qrows):
            if q.get("paired") or q["amt"] is None or q["date"] is None:
                continue
            best = None
            for ci in free:
                c = crows[ci]
                if c["acct"] != q["acct"] or c["amt"] != q["amt"] or c["date"] is None:
                    continue
                gap = abs((c["date"] - q["date"]).days)
                same_units = q["units"] is not None and c["units"] is not None and abs(q["units"]) == abs(c["units"])
                if (pass_ == 0 and gap == 0 and same_units) or (pass_ == 1 and gap == 0) or (pass_ == 2 and gap <= 5):
                    if best is None or gap < best[0]:
                        best = (gap, ci)
            if best:
                free.remove(best[1])
                q["paired"] = True
                pairs.append((q, crows[best[1]], best[0]))
    grid = Counter((q["type"], c["type"]) for q, c, _ in pairs)
    say(f"  pairs: {len(pairs)} of {len(qrows)} QFX rows and {len(crows)} CSV rows")
    for (qt, ct), n in grid.most_common():
        say(f"    {qt}  <->  {ct}: {n}")
    gaps = Counter(g for _, _, g in pairs)
    say("  trade date gap in pairs (days: count): " + ", ".join(f"{g}: {n}" for g, n in sorted(gaps.items())))
    def agree(key):
        both = [(q[key], c[key]) for q, c, _ in pairs if q[key] is not None and c[key] is not None]
        same = sum(1 for a, b in both if (abs(a) == abs(b) if isinstance(a, Decimal) else a == b))
        return f"{same}/{len(both)} agree ({len(pairs) - len(both)} pairs lack it on a side)"
    say("  shares: " + agree("units"))
    say("  price: " + agree("price"))
    say("  settlement date: " + agree("settle"))
    unq = Counter(q["type"] for q in qrows if not q.get("paired"))
    unc = Counter(crows[i]["type"] for i in free)
    say("  QFX rows unpaired: " + (", ".join(f"{t} {n}" for t, n in unq.most_common()) or "none"))
    say("  CSV rows unpaired: " + (", ".join(f"{t} {n}" for t, n in unc.most_common()) or "none"))


def main(paths):
    if not paths:
        sys.exit(__doc__)
    qrows, crows = [], []
    for i, p in enumerate(paths, 1):
        with open(p, encoding="utf-8-sig", errors="replace") as f:
            text = f.read()
        if "<OFX>" in text.upper():
            qrows += qfx_rows(parse_ofx(text), f"file {i}")
        else:
            crows += csv_rows(text, f"file {i}")
    if qrows and crows:
        pair(qrows, crows)
    leaked = 0
    for line in out_lines:
        low = line.lower()
        if any(s in low for s in secrets):
            leaked += 1
            print("(line held a value from the files; not shown)")
        else:
            print(line)
    if leaked:
        print(f"{leaked} line(s) blanked: they held a value from the files.", file=sys.stderr)


if __name__ == "__main__":
    main(sys.argv[1:])
