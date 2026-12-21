#!/usr/bin/env python3
"""Rewrite a Quicken QIF export so it bears no relation to the original (#106).

    just qif-anonymize IN.QIF OUT.QIF

Made for the first-install check (#95, release checklist §8): a file
with a real export's size and Quicken's quirks, and nothing real in it.
Run it on your own machine; look at the output before anyone else
does. Never commit the output: ratios between amounts survive.

- Names: accounts, categories, classes/tags, payees, securities and
  tickers become made-up names, the same original always the same
  fake (case ignored), so transfers, the category tree and payee
  history stay consistent. Quicken's own `_` categories and the
  "Opening Balance" payee stay.
- Memos become "memo"; addresses and descriptions go; check numbers
  move by one random offset; other Num text is kept only if it is a
  common Quicken word (ATM, DEP, EFT, ...).
- Amounts are scaled by one random factor, in integer cents, rounded
  half-even on the size, so both sides of a transfer still match.
  Split lines are put right to the cent so they still add up to the
  total (the difference goes to the largest split line that is not a
  transfer). Shares stay; prices scale with the amounts.
- Dates move back by one random number of days; gaps stay. Each date
  is written in the form it had (1/ 2'05, 12/31/99, 2005-01-02).
- Sections Kansha does not read, and field codes it does not know,
  are dropped and counted on stderr.

The factor, the offsets and the name maps are never written anywhere.
At the end it checks its own output: record counts, split sums, and
that no original name, memo or address of four or more characters
appears in it. Anything found is listed on stderr, not in the file.
"""

import random
import re
import sys
from collections import Counter
from datetime import date, timedelta
from decimal import ROUND_HALF_EVEN, Decimal, InvalidOperation

RNG = random.SystemRandom()

BANK_TYPES = {"bank", "cash", "ccard", "oth a", "oth l"}
INVEST_TYPES = {"invst", "port", "mutual", "401(k)/403(b)", "401(k)"}
KEPT_PAYEES = {"opening balance"}
KEPT_NUMS = {
    "atm", "dep", "deposit", "eft", "print", "txfr", "xfer", "transfer",
    "online", "send", "debit", "pos", "ach", "wire", "fee", "int", "div",
}
# Field codes per kind of record; anything else is dropped and counted.
BANK_CODES = set("DTUCNPMLSE$%A")
INVEST_CODES = set("DNYIQOTUCPML$")
ACCOUNT_CODES = set("NTDL$/")
CAT_CODES = set("NDTIERB")
TAG_CODES = set("ND")
SECURITY_CODES = set("NSTG")
MEMORIZED_CODES = BANK_CODES | INVEST_CODES | {"K"}


class Fuzz:
    def __init__(self):
        # One factor, well away from 1, to the millionth.
        lo, hi = RNG.choice([(0.35, 0.8), (1.25, 2.8)])
        self.k = Decimal(f"{RNG.uniform(lo, hi):.6f}")
        self.days = RNG.randint(120, 1500)
        self.check_offset = RNG.randint(1000, 8000)
        self.maps = {kind: {} for kind in ("account", "cat", "tag", "payee", "security", "ticker")}
        self.counters = Counter()
        self.dropped = Counter()
        self.originals = set()  # long enough to look for in the output
        self.kept_nums = Counter()

    # --- names -------------------------------------------------------

    def remember(self, s):
        s = s.strip()
        if len(s) >= 4:
            self.originals.add(s.casefold())

    def fake(self, kind, original, label):
        key = original.strip().casefold()
        m = self.maps[kind]
        if key not in m:
            self.counters[kind] += 1
            m[key] = f"{label} {self.counters[kind]}"
            self.remember(original)
        return m[key]

    def account(self, name):
        return self.fake("account", name, "Account")

    def ticker(self, sym):
        key = sym.strip().casefold()
        m = self.maps["ticker"]
        if key not in m:
            self.counters["ticker"] += 1
            n, letters = self.counters["ticker"], ""
            while True:
                n, r = divmod(n - 1, 26)
                letters = chr(65 + r) + letters
                if n == 0:
                    break
            m[key] = "ZQ" + letters.rjust(2, "A")
            self.remember(sym)
        return m[key]

    def security(self, name):
        """A Y line: a security's name, or now and then its ticker."""
        key = name.strip().casefold()
        if key not in self.maps["security"] and key in self.maps["ticker"]:
            return self.maps["ticker"][key]
        return self.fake("security", name, "Security")

    def path(self, kind, label, text):
        """Category or class path, mapped part by part: A:B keeps its parent."""
        out, prefix = [], ""
        for part in text.split(":"):
            prefix = f"{prefix}:{part}" if prefix else part
            if kind == "cat" and part.strip().startswith("_"):
                out.append(part)
            else:
                full = self.fake(kind, prefix, label)
                out.append(full.split(":")[-1])
                self.remember(part)
        return ":".join(out)

    def category(self, value):
        """An L or S value: Cat:Sub, [Account], either with /Class."""
        v = value.strip()
        if not v or v.startswith("--"):
            return value
        lead = "|" if v.startswith("|") else ""
        v = v[len(lead):]
        cls = ""
        if "/" in v:
            v, c = v.split("/", 1)
            cls = "/" + self.path("tag", "Tag", c) if c.strip() else "/"
        if v.startswith("[") and "]" in v:
            name, rest = v[1:].split("]", 1)
            v = f"[{self.account(name)}]{rest}"
        elif v:
            v = self.path("cat", "Category", v)
        return lead + v + cls

    def payee(self, p):
        void = ""
        if p.startswith("**VOID**"):
            void, p = "**VOID**", p[len("**VOID**"):]
        if not p.strip() or p.strip().casefold() in KEPT_PAYEES:
            return void + p
        return void + self.fake("payee", p, "Payee")

    def num(self, n):
        s = n.strip()
        if not s:
            return n
        if s.isdigit():
            return str(int(s) + self.check_offset)
        if s.casefold() in KEPT_NUMS:
            return n
        self.kept_nums["(other text dropped)"] += 1
        return ""

    # --- numbers -----------------------------------------------------

    def money(self, text):
        """Scale an amount; None if it is not a plain number."""
        cents = parse_cents(text)
        if cents is None:
            return None
        return self.scale(cents)

    def scale(self, cents):
        size = (Decimal(abs(cents)) * self.k).quantize(Decimal(1), rounding=ROUND_HALF_EVEN)
        return int(size) * (-1 if cents < 0 else 1)

    def price(self, text):
        d = parse_decimal(text)
        if d is None:
            return text
        out = (d * self.k).quantize(Decimal("0.000001"), rounding=ROUND_HALF_EVEN).normalize()
        return format(out, "f")

    # --- dates -------------------------------------------------------

    def date(self, text):
        return shift_date(text, self.days)


def parse_decimal(text):
    s = text.strip().replace(",", "").replace("$", "")
    if not s:
        return None
    try:
        if " " in s and "/" in s:  # 12 1/4
            whole, frac = s.rsplit(" ", 1)
            n, d = frac.split("/")
            w = Decimal(whole)
            f = Decimal(n) / Decimal(d)
            return w - f if w < 0 else w + f
        if "/" in s:
            n, d = s.split("/")
            return Decimal(n) / Decimal(d)
        return Decimal(s)
    except (InvalidOperation, ValueError, ZeroDivisionError):
        return None


def parse_cents(text):
    d = parse_decimal(text)
    if d is None:
        return None
    return int((d * 100).quantize(Decimal(1), rounding=ROUND_HALF_EVEN))


def write_cents(cents, like):
    """Cents as Quicken writes them: 1,234.56 if the original had commas."""
    sign = "-" if cents < 0 else ""
    whole, frac = divmod(abs(cents), 100)
    w = f"{whole:,}" if "," in like else str(whole)
    return f"{sign}{w}.{frac:02d}"


DATE = re.compile(r"^\s*(\d{1,2})/\s*(\d{1,2})\s*(['/])\s*(\d{1,4})\s*$")
ISO = re.compile(r"^\s*(\d{4})-(\d{2})-(\d{2})\s*$")


def shift_date(text, days):
    m = ISO.match(text)
    if m:
        d = date(int(m[1]), int(m[2]), int(m[3])) - timedelta(days=days)
        return d.isoformat()
    m = DATE.match(text)
    if not m:
        return None
    a, b, sep, y = int(m[1]), int(m[2]), m[3], m[4]
    if len(y) == 4:
        year = int(y)
    elif sep == "'":
        year = 2000 + int(y)
    else:
        year = 1900 + int(y)
    # Month first (Quicken's US export); a day over 12 first means day first.
    day_first = a > 12
    month, day = (b, a) if day_first else (a, b)
    d = date(year, month, day) - timedelta(days=days)
    first, second = (d.day, d.month) if day_first else (d.month, d.day)
    pad_b = re.search(r"/\s+\d", text) is not None
    s2 = f"{second:2d}" if pad_b else str(second)
    if len(y) == 4:
        return f"{first}/{s2}{sep}{d.year}"
    if d.year >= 2000:
        yy = d.year - 2000
        pad_y = re.search(r"'\s+\d", text) is not None
        return f"{first}/{s2}'{yy:2d}" if pad_y else f"{first}/{s2}'{yy:02d}"
    return f"{first}/{s2}/{d.year - 1900:02d}"


# --- records ----------------------------------------------------------


def fields_of(lines):
    """(code, value, line ending) per field line."""
    out = []
    for raw in lines:
        body = raw.rstrip("\r\n")
        end = raw[len(body):]
        if body.strip():
            out.append([body[0], body[1:], end])
    return out


def join(fields):
    return "".join(f"{c}{v}{e}" for c, v, e in fields)


def bank_record(fz, fields, codes):
    out = []
    for c, v, e in fields:
        if c not in codes:
            fz.dropped[f"field {c}"] += 1
            continue
        if c == "A":
            fz.remember(v)
            fz.dropped["address lines"] += 1
            continue
        if c == "D":
            d = fz.date(v)
            if d is None:
                fz.dropped["unreadable dates (kept)"] += 1
                d = v
            out.append([c, d, e])
        elif c in "TU$O":
            cents = parse_cents(v)
            out.append([c, write_cents(fz.scale(cents), v) if cents is not None else v, e])
        elif c == "I":  # a memorized investment transaction
            out.append([c, fz.price(v), e])
        elif c == "Y":
            out.append([c, fz.security(v) if v.strip() else v, e])
        elif c == "N" and kind_is_action(v):
            out.append([c, v, e])
        elif c == "N":
            out.append([c, fz.num(v), e])
        elif c == "P":
            out.append([c, fz.payee(v), e])
        elif c in "ME":
            if v.strip():
                fz.remember(v)
                v = "memo"
            out.append([c, v, e])
        elif c in "LS":
            out.append([c, fz.category(v), e])
        else:  # C, %, K
            out.append([c, v, e])
    fix_splits(fields, out)
    return out


INVEST_ACTIONS = {
    "buy", "buyx", "sell", "sellx", "div", "divx", "cglong", "cglongx", "cgmid",
    "cgmidx", "cgshort", "cgshortx", "intinc", "intincx", "reinvdiv", "reinvint",
    "reinvlg", "reinvmd", "reinvsh", "shrsin", "shrsout", "stksplit", "rtrncap",
    "rtrncapx", "miscinc", "miscincx", "miscexp", "miscexpx", "margint",
    "margintx", "xin", "xout", "contribx", "withdrwx", "cash", "reminder",
}


def kind_is_action(v):
    """A memorized investment transaction's N is its action, not a Num."""
    return v.strip().casefold() in INVEST_ACTIONS


def fix_splits(before, after):
    """Make the scaled split lines add up to the scaled total again."""

    def amounts(fs):
        total, splits = None, []
        cat = None
        for i, (c, v, _) in enumerate(fs):
            if c in "TU" and total is None:
                total = (i, parse_cents(v))
            elif c == "S":
                cat = v
            elif c == "$":
                splits.append((i, parse_cents(v), cat or ""))
                cat = None
        return total, splits

    t0, s0 = amounts(before)
    if t0 is None or not s0 or t0[1] is None or any(s[1] is None for s in s0):
        return
    if sum(s[1] for s in s0) != t0[1]:
        return  # it did not add up before either
    t1, s1 = amounts(after)
    diff = t1[1] - sum(s[1] for s in s1)
    if diff == 0:
        return
    free = [s for s in s1 if not s[2].strip().lstrip("|").startswith("[")]
    if free:
        i, cents, _ = max(free, key=lambda s: abs(s[1]))
        after[i][1] = write_cents(cents + diff, after[i][1])
    else:  # every line is a transfer: the total follows them
        i = t1[0]
        after[i][1] = write_cents(t1[1] - diff, after[i][1])


def invest_record(fz, fields):
    out = []
    for c, v, e in fields:
        if c not in INVEST_CODES:
            fz.dropped[f"field {c}"] += 1
            continue
        if c == "D":
            d = fz.date(v)
            if d is None:
                fz.dropped["unreadable dates (kept)"] += 1
                d = v
            out.append([c, d, e])
        elif c in "TUO$":
            cents = parse_cents(v)
            out.append([c, write_cents(fz.scale(cents), v) if cents is not None else v, e])
        elif c == "I":
            out.append([c, fz.price(v), e])
        elif c == "Y":
            out.append([c, fz.security(v) if v.strip() else v, e])
        elif c == "P":
            out.append([c, fz.payee(v), e])
        elif c == "M":
            if v.strip():
                fz.remember(v)
                v = "memo"
            out.append([c, v, e])
        elif c == "L":
            out.append([c, fz.category(v), e])
        else:  # N (action), Q (shares), C
            out.append([c, v, e])
    return out


def account_record(fz, fields):
    out = []
    for c, v, e in fields:
        if c not in ACCOUNT_CODES:
            fz.dropped[f"account field {c}"] += 1
        elif c == "N":
            out.append([c, fz.account(v), e])
        elif c == "D":
            if v.strip():
                fz.remember(v)
        elif c in "L$":
            cents = parse_cents(v)
            out.append([c, write_cents(fz.scale(cents), v) if cents is not None else v, e])
        elif c == "/":
            out.append([c, fz.date(v) or v, e])
        else:
            out.append([c, v, e])
    return out


def list_record(fz, fields, codes, name):
    out = []
    for c, v, e in fields:
        if c not in codes:
            fz.dropped[f"list field {c}"] += 1
        elif c == "N":
            out.append([c, name(v), e])
        elif c == "D":
            if v.strip():
                fz.remember(v)
        elif c == "B":
            cents = parse_cents(v)
            out.append([c, write_cents(fz.scale(cents), v) if cents is not None else v, e])
        else:
            out.append([c, v, e])
    return out


def security_record(fz, fields):
    out = []
    for c, v, e in fields:
        if c not in SECURITY_CODES:
            fz.dropped[f"security field {c}"] += 1
        elif c == "S":
            out.append([c, fz.ticker(v) if v.strip() else v, e])
        elif c == "N":
            out.append([c, fz.fake("security", v, "Security"), e])
        else:
            out.append([c, v, e])
    return out


def price_line(fz, raw):
    body = raw.rstrip("\r\n")
    end = raw[len(body):]
    parts = re.split(r',(?=(?:[^"]*"[^"]*")*[^"]*$)', body)
    if len(parts) < 2:
        return raw
    sym = parts[0].strip().strip('"')
    key = sym.casefold()
    if key in fz.maps["ticker"]:
        new = fz.maps["ticker"][key]
    elif key in fz.maps["security"]:
        new = fz.maps["security"][key]
    else:
        new = fz.ticker(sym)
    quoted = parts[0].strip().startswith('"')
    parts[0] = f'"{new}"' if quoted else new
    parts[1] = fz.price(parts[1])
    if len(parts) > 2:
        dq = parts[2].strip().startswith('"')
        d = fz.date(parts[2].strip().strip('"')) or parts[2].strip().strip('"')
        parts[2] = f'"{d}"' if dq else d
    return ",".join(parts) + end


# --- the file ---------------------------------------------------------


def section_kind(header):
    h = header.strip().casefold()
    if h.startswith("!option") or h.startswith("!clear"):
        return "pass"
    if h == "!account":
        return "account"
    if not h.startswith("!type:"):
        return None
    t = h[len("!type:"):].strip()
    if t == "cat":
        return "cat"
    if t in ("tag", "class"):
        return "tag"
    if t == "security":
        return "security"
    if t == "prices":
        return "prices"
    if t == "memorized":
        return "memorized"
    if t in INVEST_TYPES:
        return "invest"
    if t in BANK_TYPES:
        return "bank"
    return None


def first_pass(fz, lines):
    """Name the securities and tickers first, so Y lines and prices agree."""
    kind = None
    rec = []
    for raw in lines:
        s = raw.strip()
        if s.startswith("!"):
            kind = section_kind(s)
            rec = []
        elif s.startswith("^"):
            if kind == "security":
                fs = {c: v for c, v, _ in fields_of(rec)}
                if fs.get("S", "").strip():
                    fz.ticker(fs["S"])
                if fs.get("N", "").strip():
                    fz.fake("security", fs["N"], "Security")
            rec = []
        else:
            rec.append(raw)


def anonymize(fz, text):
    lines = text.splitlines(keepends=True)
    first_pass(fz, lines)
    out = []
    kind = "none"
    rec = []
    counts = Counter()

    def flush(end_line):
        nonlocal rec
        if not rec:
            if end_line is not None and kind is not None:
                out.append(end_line)
            return
        fields = fields_of(rec)
        rec = []
        if kind is None:
            return
        if kind == "account":
            new = account_record(fz, fields)
        elif kind == "cat":
            new = list_record(fz, fields, CAT_CODES, lambda v: fz.path("cat", "Category", v))
        elif kind == "tag":
            new = list_record(fz, fields, TAG_CODES, lambda v: fz.path("tag", "Tag", v))
        elif kind == "security":
            new = security_record(fz, fields)
        elif kind == "memorized":
            new = bank_record(fz, fields, MEMORIZED_CODES)
        elif kind == "invest":
            new = invest_record(fz, fields)
        elif kind == "bank":
            new = bank_record(fz, fields, BANK_CODES)
        else:  # data before any header: Kansha skips it, so does this
            fz.dropped["records before any header"] += 1
            return
        counts[kind] += 1
        out.append(join(new))
        if end_line is not None:
            out.append(end_line)

    for raw in lines:
        s = raw.strip()
        if not s:
            if kind is not None:
                out.append(raw)
            continue
        if s.startswith("!"):
            flush(None)
            kind = section_kind(s)
            if kind is None:
                fz.dropped[f"section {s}"] += 1
            else:
                out.append(raw)
            continue
        if kind == "prices":
            out.append(price_line(fz, raw))
            counts["prices"] += 1
            continue
        if s.startswith("^"):
            flush(raw)
            continue
        rec.append(raw)
    flush(None)
    return "".join(out), counts


def count_records(text):
    counts = Counter()
    kind = "none"
    has = False
    for raw in text.splitlines():
        s = raw.strip()
        if s.startswith("!"):
            kind = section_kind(s)
        elif kind == "prices" and s:
            counts["prices"] += 1
        elif s.startswith("^"):
            if has and kind not in (None, "pass", "none"):
                counts[kind] += 1
            has = False
        elif s:
            has = True
    return counts


def split_sums_off(text):
    """Records whose split lines no longer add up to the total."""
    bad = 0
    t, splits = None, []
    for raw in text.splitlines():
        s = raw.strip()
        if s.startswith("^") or s.startswith("!"):
            if t is not None and splits and sum(splits) != t:
                bad += 1
            t, splits = None, []
        elif s[:1] in ("T", "U") and t is None:
            t = parse_cents(s[1:])
        elif s[:1] == "$":
            c = parse_cents(s[1:])
            splits.append(c or 0)
    return bad


def name_text(text):
    """The output's text where names, memos and addresses go: not headers,
    account or security types, or investment actions, which are Quicken's
    own words ("Bank", "Buy") and may equal a name by chance."""
    out = []
    kind = None
    for raw in text.splitlines():
        s = raw.strip()
        if not s or s.startswith("^"):
            continue
        if s.startswith("!"):
            kind = section_kind(s)
            continue
        if kind == "prices":
            out.append(s.split(",")[0])
            continue
        code = s[0]
        if code == "T" and kind in ("account", "security"):
            continue
        if code == "N" and kind == "invest":
            continue
        if code in "TU$OIQDC%/":
            continue
        out.append(s[1:])
    return "\n".join(out)


def words(s):
    return tuple(re.findall(r"\w+", s.casefold()))


def leaks(originals, text):
    """Originals whose words appear, in order and whole, on one line of
    text. A set lookup per run of words on each line: searching the whole
    output once per original takes hours on a real export."""
    targets = {}
    for o in originals:
        w = words(o)
        if w:
            targets[w] = o
    if not targets:
        return set()
    longest = max(len(w) for w in targets)
    found = set()
    for line in text.splitlines():
        w = words(line)
        for i in range(len(w)):
            for j in range(i + 1, min(i + longest, len(w)) + 1):
                hit = targets.get(w[i:j])
                if hit is not None:
                    found.add(hit)
    return found


def main():
    if len(sys.argv) != 3:
        sys.exit("usage: qif-anonymize IN.QIF OUT.QIF")
    src, dst = sys.argv[1], sys.argv[2]
    data = open(src, "rb").read()
    try:
        text, encoding = data.decode("utf-8"), "utf-8"
    except UnicodeDecodeError:
        text, encoding = data.decode("cp1252"), "cp1252"
    fz = Fuzz()
    new, written = anonymize(fz, text)
    with open(dst, "wb") as f:
        f.write(new.encode(encoding))

    before, after = count_records(text), count_records(new)
    err = sys.stderr.write
    err(f"wrote {dst} ({encoding})\n")
    err("records       original  output\n")
    for k in sorted(set(before) | set(after)):
        mark = "" if before[k] == after[k] else "   <- differs"
        err(f"  {k:<12}{before[k]:>9}{after[k]:>8}{mark}\n")
    names = ", ".join(f"{len(m)} {k}" for k, m in fz.maps.items())
    err(f"names made up: {names}\n")
    if fz.dropped:
        err("dropped: " + ", ".join(f"{n} {k}" for k, n in sorted(fz.dropped.items())) + "\n")
    if fz.kept_nums:
        err(f"Num text dropped: {fz.kept_nums['(other text dropped)']}\n")
    off = split_sums_off(new) - split_sums_off(text)
    err(f"split totals put out by the scaling: {max(off, 0)}\n")

    found = sorted(leaks(fz.originals, name_text(new)))
    if found:
        err(f"LOOK: {len(found)} original texts still appear in the output:\n")
        for o in found:
            err(f"  {o}\n")
        sys.exit(1)
    err("no original name, memo or address of 4+ characters appears in the output\n")


if __name__ == "__main__":
    main()
