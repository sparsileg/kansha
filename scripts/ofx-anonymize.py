#!/usr/bin/env python3
"""Rewrite bank, card and investment downloads (OFX, QFX) so they bear
no relation to the originals (#107, #108, #109).

    just ofx-anonymize OUTDIR IN.QFX [IN2.OFX ...]

Made for trying the OFX import on real downloads with nothing real in
them. Give overlapping downloads in one run: they get the same fakes,
so a row in two files still looks like the same row (its FITID, date
and amount), as duplicate checks need. Each run makes different
files. Run it on your own machine; look at the output before anyone
else does. Never commit the output: ratios between amounts survive.

- Payees (NAME) become "Payee 1", "Payee 2", ..., the same original
  always the same fake (case ignored); memos become "memo".
- Account numbers, routing numbers, FITIDs and reference numbers get
  random digits and letters of the same shape, the same original
  always the same fake. Masking characters (X, *) stay.
- Check numbers move by one random offset.
- Investment files: tickers become FND1X, FND2X, ... and fund names
  "Fund 1", ..., except the settlement funds (VMFXX, SPAXX, ...),
  which the import needs; CUSIPs get random characters. Share counts
  are scaled by the amounts' factor, keeping their decimal places;
  prices stay, so shares times price still comes near the total.
- Amounts are scaled by one random factor, in integer cents, rounded
  half-even. Each statement's ledger balance is put right so that it
  still equals its opening balance (scaled) plus its rows as written;
  the available balance keeps its distance from it (scaled).
- Dates move back by one random number of days; times and time zones
  stay.
- The institution (ORG, FID, INTU.BID), codes and types stay: the
  import needs them, and they say nothing about you.
- Every other tag with a value is dropped and counted on stderr.
- Output files are named statement-1.qfx, statement-2.ofx, ...: a
  download's name often holds the account number.

The factor, the offsets and the maps are never written anywhere. At
the end it checks its own output: row counts, distinct FITIDs, and
that no original payee, memo or number of four or more characters
appears in any value. Anything found is listed on stderr.
"""

import os
import random
import re
import string
import sys
from collections import Counter
from decimal import ROUND_HALF_EVEN, Decimal, InvalidOperation
from datetime import date, timedelta

RNG = random.SystemRandom()

# Tags whose values stay as written.
KEPT = {
    "CODE", "SEVERITY", "LANGUAGE", "CURDEF", "CURSYM", "CURRATE",
    "TRNTYPE", "ACCTTYPE", "ORG", "FID", "INTU.BID", "SIC",
    "CORRECTACTION", "SUBACCTFUND", "INV401KSOURCE",
    # Investment statements (#109).
    "BROKERID", "UNIQUEIDTYPE", "INCOMETYPE", "TFERACTION", "SUBACCTSEC",
    "SUBACCTTO", "SUBACCTFROM", "POSTYPE", "HELDINACCT", "BUYTYPE",
    "SELLTYPE", "UNITPRICE", "REINVDIV", "REINVCG",
}
# Identifiers: same shape, random characters.
IDS = {"ACCTID", "BANKID", "BRANCHID", "FITID", "CORRECTFITID", "REFNUM",
       "SRVRTID", "TRNUID", "PAYEEID", "UNIQUEID"}
AMOUNTS = {"TRNAMT", "BALAMT", "TOTAL", "COMMISSION", "FEES", "LOAD",
           "WITHHOLDING", "TAXES", "MKTVAL", "AVAILCASH", "AVGCOSTBASIS",
           "MARGINBALANCE", "SHORTBALANCE", "BUYPOWER"}
SHARES = {"UNITS"}
SETTLEMENT = {"VMFXX", "SPAXX", "FDRXX", "FZFXX", "SPRXX"}
MASK = set("Xx*#")

TAG = re.compile(r"<([A-Za-z0-9._]+)>([^<]*?)(\s*)(?:(</\1>)(\s*))?(?=<|$)", re.S)
FILEUID = re.compile(r"((?:OLD|NEW)FILEUID\s*[:=]\s*\"?)([^\"\s?]+)")


class Fuzz:
    def __init__(self):
        lo, hi = RNG.choice([(0.35, 0.8), (1.25, 2.8)])
        self.k = Decimal(f"{RNG.uniform(lo, hi):.6f}")
        self.days = RNG.randint(120, 1500)
        self.check_offset = RNG.randint(1000, 8000)
        self.payees = {}
        self.tickers = {}
        self.funds = {}
        self.ids = {}
        self.taken = set()
        self.originals = set()
        self.dropped = Counter()
        # Per statement: original and written sums of its rows.
        self.sum_in = self.sum_out = 0
        self.ledger = None  # (original, written) ledger balance, in cents
        self.where = None  # LEDGERBAL or AVAILBAL, for a BALAMT

    def remember(self, s):
        s = s.strip()
        if len(s) >= 4:
            self.originals.add(s.casefold())

    def payee(self, name):
        key = name.strip().casefold()
        if key not in self.payees:
            self.payees[key] = f"Payee {len(self.payees) + 1}"
            self.remember(name)
        return self.payees[key]

    def ticker(self, value):
        key = value.strip().upper()
        if key in SETTLEMENT:
            return value
        if key not in self.tickers:
            self.tickers[key] = f"FND{len(self.tickers) + 1}X"
            self.remember(value)
        return self.tickers[key]

    def fund(self, name):
        key = name.strip().casefold()
        if key not in self.funds:
            self.funds[key] = f"Fund {len(self.funds) + 1}"
            self.remember(name)
        return self.funds[key]

    def shares(self, text):
        s = text.strip()
        try:
            d = Decimal(s)
        except InvalidOperation:
            self.dropped["UNITS (not a number)"] += 1
            return None
        places = -d.as_tuple().exponent if d.as_tuple().exponent < 0 else 0
        out = (d * self.k).quantize(Decimal(1).scaleb(-places), rounding=ROUND_HALF_EVEN)
        return f"{out:f}"

    def ident(self, value):
        key = value.strip()
        if key not in self.ids:
            while True:
                fake = "".join(shape(c) for c in key)
                if fake not in self.taken and (fake != key or not any(c.isalnum() for c in key)):
                    break
            self.ids[key] = fake
            self.taken.add(fake)
            self.remember("".join(c for c in key if c not in MASK))
        return self.ids[key]

    def scale(self, cents):
        size = (Decimal(abs(cents)) * self.k).quantize(Decimal(1), rounding=ROUND_HALF_EVEN)
        return int(size) * (-1 if cents < 0 else 1)

    def amount(self, tag, text):
        cents = parse_cents(text)
        if cents is None:
            self.dropped[f"{tag} (not a number)"] += 1
            return None
        if tag == "TRNAMT":
            out = self.scale(cents)
            self.sum_in += cents
            self.sum_out += out
        elif self.where == "LEDGERBAL":
            out = self.scale(cents - self.sum_in) + self.sum_out
            self.ledger = (cents, out)
        elif self.where == "AVAILBAL" and self.ledger:
            out = self.scale(cents - self.ledger[0]) + self.ledger[1]
        else:
            out = self.scale(cents)
        return write_cents(out, text)

    def date(self, text):
        m = re.match(r"(\d{8})(.*)$", text.strip(), re.S)
        if not m:
            return text
        try:
            d = date(int(m[1][:4]), int(m[1][4:6]), int(m[1][6:8]))
        except ValueError:
            return text
        return (d - timedelta(days=self.days)).strftime("%Y%m%d") + m[2]


def shape(c):
    if c in MASK or not c.isalnum():
        return c
    if c.isdigit():
        return RNG.choice(string.digits)
    return RNG.choice(string.ascii_uppercase if c.isupper() else string.ascii_lowercase)


def parse_cents(text):
    s = text.strip().replace(" ", "")
    if "," in s and "." not in s:
        s = s.replace(",", ".")
    try:
        d = Decimal(s)
    except InvalidOperation:
        return None
    return int((d * 100).quantize(Decimal(1), rounding=ROUND_HALF_EVEN))


def write_cents(cents, like):
    s = like.strip()
    sign = "-" if cents < 0 else ("+" if s.startswith("+") else "")
    point = "," if ("," in s and "." not in s) else "."
    whole, frac = divmod(abs(cents), 100)
    return f"{sign}{whole}{point}{frac:02d}"


def rewrite(fz, tag, value):
    """The new value of a tag, or None to drop it."""
    t = tag.upper()
    v = value.strip()
    if t in ("STMTRS", "CCSTMTRS", "INVSTMTRS"):
        fz.sum_in = fz.sum_out = 0
        fz.ledger = None
    if t in ("LEDGERBAL", "AVAILBAL"):
        fz.where = t
    if not v:
        return value  # an aggregate
    if t in KEPT:
        return value
    if t.startswith("DT"):
        return fz.date(value)
    if t in AMOUNTS:
        return fz.amount(t, value)
    if t in SHARES:
        return fz.shares(value)
    if t in IDS:
        return fz.ident(value)
    if t == "TICKER":
        return fz.ticker(value)
    if t == "SECNAME":
        return fz.fund(value)
    if t == "NAME":
        return fz.payee(value)
    if t == "MEMO":
        fz.remember(value)
        return "memo"
    if t == "CHECKNUM" and v.isdigit():
        return str(int(v) + fz.check_offset)
    fz.remember(value)
    fz.dropped[t] += 1
    return None


def anonymize(fz, text):
    def one(m):
        tag, value, space, close, after = m[1], m[2], m[3], m[4] or "", m[5] or ""
        new = rewrite(fz, tag, value)
        if new is None:
            return ""
        return f"<{tag}>{new}{space}{close}{after}"

    start = text.find("<OFX>")
    if start < 0:
        start = text.upper().find("<OFX>")
    if start < 0:
        raise SystemExit("no <OFX> element: not an OFX or QFX file")
    head = FILEUID.sub(lambda m: m[1] + (m[2] if m[2].upper() == "NONE" else fz.ident(m[2])), text[:start])
    return head + TAG.sub(one, text[start:])


def values(text):
    """Values that could hold an original: not dates or amounts, whose
    digits would match account numbers by chance."""
    return [
        m[2].strip().casefold()
        for m in TAG.finditer(text)
        if m[2].strip()
        and not m[1].upper().startswith("DT")
        and m[1].upper() not in AMOUNTS | SHARES | {"UNITPRICE"}
    ]


def tag_values(text, name):
    return [m[2].strip() for m in TAG.finditer(text) if m[1].upper() == name and m[2].strip()]


def main():
    if len(sys.argv) < 3:
        sys.exit("usage: ofx-anonymize OUTDIR IN.QFX [IN2.OFX ...]")
    out_dir, sources = sys.argv[1], sys.argv[2:]
    os.makedirs(out_dir, exist_ok=True)
    fz = Fuzz()
    err = sys.stderr.write
    written = []
    bad = False
    for i, src in enumerate(sources, 1):
        data = open(src, "rb").read()
        try:
            text, encoding = data.decode("utf-8"), "utf-8"
        except UnicodeDecodeError:
            text, encoding = data.decode("cp1252"), "cp1252"
        new = anonymize(fz, text)
        ext = os.path.splitext(src)[1].lower() or ".ofx"
        dst = os.path.join(out_dir, f"statement-{i}{ext}")
        with open(dst, "wb") as f:
            f.write(new.encode(encoding))
        written.append(new)
        rows_in, rows_out = len(tag_values(text, "FITID")), len(tag_values(new, "FITID"))
        ids_in, ids_out = len(set(tag_values(text, "FITID"))), len(set(tag_values(new, "FITID")))
        mark = "" if (rows_in, ids_in) == (rows_out, ids_out) else "   <- differs"
        if mark:
            bad = True
        err(f"wrote {dst} ({encoding}): {rows_out} rows, {ids_out} distinct FITIDs{mark}\n")
    err(f"made up: {len(fz.payees)} payees, {len(fz.funds)} funds, {len(fz.ids)} numbers\n")
    if fz.dropped:
        err("dropped: " + ", ".join(f"{n} {k}" for k, n in sorted(fz.dropped.items())) + "\n")

    found = sorted({o for new in written for v in values(new) for o in fz.originals if o in v})
    if found:
        err(f"LOOK: {len(found)} original texts still appear in the output:\n")
        for o in found:
            err(f"  {o}\n")
        sys.exit(1)
    if bad:
        sys.exit(1)
    err("no original payee, memo or number of 4+ characters appears in the output\n")


if __name__ == "__main__":
    main()
