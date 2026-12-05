#!/usr/bin/env python3
"""Exercise the built synthetic helper, not a live filesystem or service."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HELPER = Path(sys.argv.pop(1)).resolve(strict=True)

class NativeFixture(unittest.TestCase):
    def request(self, data, expected):
        with tempfile.TemporaryDirectory(prefix="gc-files-native-test-") as td:
            env = dict(os.environ, TMPDIR=td)
            result = subprocess.run([str(HELPER)], input=data, capture_output=True, env=env, timeout=10)
            self.assertEqual(result.returncode, 0)
            self.assertEqual(result.stderr, b"")
            self.assertLessEqual(len(result.stdout), 1048576)
            self.assertEqual(list(Path(td).iterdir()), [])
            value = json.loads(result.stdout)
            self.assertEqual(value["status"], expected)
            return value

    def body(self, operation="list", path=b".", **overrides):
        request = dict(version=1, operation=operation, provider="sample-local", grant="sample-read", path_hex=path.hex())
        if operation != "inspect":
            request.update(include_hidden=False, entries=64, scanned=10000, depth=16 if operation=="search" else 0)
        request.update(overrides)
        return json.dumps(request, separators=(",", ":")).encode()

    def test_list_hidden_and_symlink_metadata(self):
        r = self.request(self.body(), "ok")
        self.assertEqual(len(r["entries"]), 10)
        entries = {bytes.fromhex(e["path_hex"]):e for e in r["entries"]}
        self.assertNotIn(b".hidden-example", entries)
        self.assertEqual(entries[b"raw-\xff"]["bytes"], "3")
        self.assertEqual(entries[b"Sample link"]["kind"], "symlink")
        self.assertFalse(r["incomplete"])

    def test_scoped_search_and_inspect(self):
        r = self.request(self.body("search", b"Documents", query="PDF"), "ok")
        self.assertEqual({bytes.fromhex(e["path_hex"]) for e in r["entries"]},
                         {b"Documents/Reading list.pdf",b"Documents/Reference/Guide.pdf"})
        r = self.request(self.body("inspect", b"Documents/Reference/Guide.pdf"), "ok")
        self.assertEqual(r["entry"]["bytes"], "943182")

    def test_denied_or_invalid(self):
        for data, code in [
            (self.body("inspect", b".hidden-example"),"denied"),
            (self.body("inspect", b"Sample link/Reading list.pdf"),"unavailable"),
            (self.body("inspect", b"../outside"),"invalid_request"),
            (self.body(grant="different"),"denied"),
            (self.body(root="/"),"invalid_request"),
            (b'{"version":1,"version":1}',"invalid_request"),
            (b" "*16385,"request_too_large"),
        ]:
            with self.subTest(code=code):
                self.assertEqual(self.request(data,"error"),dict(version=1,status="error",code=code))

    def test_partial_empty_and_argument_refusal(self):
        self.assertTrue(self.request(self.body(entries=1),"ok")["incomplete"])
        self.assertEqual(self.request(self.body(path=b"Empty"),"ok")["entries"],[])
        result=subprocess.run([str(HELPER),"/"],input=b"",capture_output=True,timeout=10)
        self.assertNotEqual(result.returncode,0)
        self.assertEqual(result.stdout,b"")

if __name__ == "__main__":
    unittest.main()
