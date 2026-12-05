#!/usr/bin/env python3
"""Private synthetic root-session protocol qualification."""
import json,os,pathlib,subprocess,sys,tempfile,unittest
HELPER=pathlib.Path(sys.argv.pop(1)).resolve(strict=True)
ID="0123456789abcdef"*2
class Session(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory(prefix="gc-native-session-test-")
        self.root=pathlib.Path(self.temp.name)/"chosen"
        self.root.mkdir()
        (self.root/"report.txt").write_text("fixture")
        (self.root/".hidden").write_text("hidden")
        (self.root/"folder").mkdir()
        self.proc=subprocess.Popen([str(HELPER)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
    def tearDown(self):
        self.proc.stdin.close()
        if self.proc.poll() is None:
            self.proc.kill()
        self.proc.wait(timeout=5)
        self.proc.stdout.close();self.proc.stderr.close();self.temp.cleanup()
    def send(self,line):
        self.proc.stdin.write(line+b"\n");self.proc.stdin.flush()
        return json.loads(self.proc.stdout.readline())
    def prepare(self,path=None):
        return self.send(b"PREPARE "+ID.encode()+b" "+os.fsencode(path or self.root).hex().encode())
    def request(self,op="list",path=b".",**kw):
        obj=dict(version=1,operation=op,provider="p-"+ID,grant="g-"+ID,path_hex=path.hex())
        if op!="inspect":obj.update(include_hidden=False,entries=64,scanned=10000,depth=0)
        obj.update(kw)
        return self.send(b"REQUEST "+json.dumps(obj,separators=(",",":")).encode())
    def test_approval_and_close(self):
        self.assertEqual(self.prepare(),{"session":"prepared"})
        self.assertEqual(self.send(b"APPROVE"),{"session":"approved"})
        self.assertEqual(len(self.request()["entries"]),2)
        self.assertEqual(self.request("inspect",b"report.txt")["entry"]["bytes"],"7")
        self.assertEqual(self.request("inspect",b".hidden")["code"],"denied")
        self.assertEqual(self.request(grant="other")["code"],"denied")
        self.assertEqual(self.send(b"CLOSE"),{"session":"closed"})
        self.assertEqual(self.proc.wait(timeout=5),0)
    def test_no_discovery_before_approval(self):
        self.assertEqual(self.prepare(),{"session":"prepared"})
        self.assertEqual(self.request(),{"session":"refused"})
        self.assertEqual(self.proc.wait(timeout=5),0)
    def test_replacement_before_approval(self):
        self.assertEqual(self.prepare(),{"session":"prepared"})
        self.root.rename(self.root.with_name("old"));self.root.mkdir()
        self.assertEqual(self.send(b"APPROVE"),{"session":"refused"})
    def test_pinned_after_approval(self):
        self.prepare();self.send(b"APPROVE")
        self.root.rename(self.root.with_name("old"));self.root.mkdir()
        (self.root/"new").write_text("new")
        self.assertEqual(self.request("inspect",b"report.txt")["entry"]["bytes"],"7")
        self.assertEqual(self.request("inspect",b"new")["code"],"unavailable")
    def test_decline(self):
        self.prepare();self.assertEqual(self.send(b"CLOSE"),{"session":"closed"})
        self.assertEqual(self.proc.wait(timeout=5),0)
    def test_host_root_refused(self):
        self.assertEqual(self.prepare(pathlib.Path("/")),{"session":"refused"})
    def test_invalid_framing(self):
        self.prepare();self.send(b"APPROVE")
        self.proc.stdin.write(b"REQUEST "+b" "*16385+b"\n")
        self.proc.stdin.flush()
        self.assertEqual(self.proc.stdout.read(),b"")
        self.assertEqual(self.proc.wait(timeout=5),0)
    def test_symlink_refused(self):
        link=self.root.with_name("link");link.symlink_to(self.root)
        self.assertEqual(self.prepare(link),{"session":"refused"})
if __name__=="__main__":unittest.main()
