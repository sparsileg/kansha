#!/usr/bin/env python3
"""Tests of qfx-compare.py's promise to print no values: `just test-scripts`.
Every name, number and ticker here is made up."""
import contextlib
import importlib.util
import io
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True

CSV = """Run Date,Account,Account Number,Action,Symbol,Description,Type,Quantity,Price ($),Amount ($),Settlement Date
01/02/2026,Joint,Z90000001,YOU BOUGHT ZORP (ZRP) (Cash),ZRP,ZORP,Cash,12.5,40.00,-500.00,01/05/2026
01/03/2026,Joint,Z90000001,DIVIDEND RECEIVED ZORP (ZRP) (Cash),ZRP,ZORP,Cash,,,31.07,
01/04/2026,Joint,Z90000001,GIFT TO AUNT WILMA,ZRP,ZORP,Cash,,,-9.99,
"""
OFX = """<OFX><INVSTMTMSGSRSV1><INVSTMTTRNRS><INVSTMTRS><INVACCTFROM><ACCTID>Z90000001</INVACCTFROM>
<INVTRANLIST><DTSTART>20260101<DTEND>20260131
<INVBANKTRAN><STMTTRN><TRNTYPE>WILMA<DTPOSTED>20260102<TRNAMT>-500.00<FITID>ID77<NAME>ZORP</STMTTRN>
<SUBACCTFUND>CASH</INVBANKTRAN></INVTRANLIST></INVSTMTRS></INVSTMTTRNRS></INVSTMTMSGSRSV1></OFX>
"""


def output(*texts):
    """What the script prints for files holding `texts`."""
    spec = importlib.util.spec_from_file_location("qfx_compare", HERE / "qfx-compare.py")
    script = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(script)
    with tempfile.TemporaryDirectory() as d:
        paths = []
        for i, t in enumerate(texts):
            p = Path(d) / f"f{i}"
            p.write_text(t, encoding="utf-8")
            paths.append(str(p))
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(io.StringIO()):
            script.main(paths)
    return out.getvalue()


class Private(unittest.TestCase):
    def test_no_value_of_the_files_is_printed(self):
        text = output(OFX, CSV)
        for value in ("ZORP", "ZRP", "WILMA", "GIFT", "Z9000", "31.07", "500", "ID77", "2026"):
            self.assertNotIn(value.lower(), text.lower())

    def test_known_types_are_printed_and_others_are_other(self):
        text = output(CSV)
        for line in ("YOU BOUGHT: 1", "DIVIDEND RECEIVED: 1", "(other): 1"):
            self.assertIn(f"    {line}\n", text)
        self.assertNotIn("not shown", text)

    def test_values_of_four_characters_are_secret(self):
        spec = importlib.util.spec_from_file_location("qfx_compare", HERE / "qfx-compare.py")
        script = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(script)
        for v in ("ZORP", "1234", "abc", "Cash", "Dividend"):
            script.secret(v)
        self.assertEqual(script.secrets, {"zorp", "1234"})


if __name__ == "__main__":
    unittest.main()
