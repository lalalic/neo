import importlib.util
import tempfile
from pathlib import Path
from unittest import TestCase
from unittest.mock import Mock, patch

spec = importlib.util.spec_from_file_location("partner", Path(__file__).parents[1] / "scripts/taobao-partner.py")
partner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(partner)

VALID = "https://item.taobao.com/item.htm?id=1234567890"
ROW = {"shop": "Fixture", "message": "Nonbinding test", "item_url": VALID, "status": "candidate"}

class Partner(TestCase):
    def test_public_item_only(self):
        self.assertEqual(partner.item(VALID), "1234567890")
        for s in ["http://item.taobao.com/item.htm?id=1234567890",
                  "https://item.taobao.com.evil.test/item.htm?id=1234567890",
                  "https://item.taobao.com@evil.test/item.htm?id=1234567890",
                  "https://item.taobao.com/item.htm?id=bad"]:
            with self.assertRaises(ValueError):
                partner.item(s)

    def test_private_atomic_ledger(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(partner,"ROOT",Path(tmp)):
            p = partner.private_path(str(Path(tmp)/"state.json"))
            d = {"schema": partner.SCHEMA, "partners": [ROW]}
            partner.save(p,d)
            self.assertEqual(p.stat().st_mode & 0o777,0o600)
            self.assertEqual(partner.read(p),d)
            with self.assertRaises(ValueError):
                partner.private_path(str(Path(tmp)/"../other.json"))
            partner.save(p,{"schema":partner.SCHEMA,"partners":[ROW,ROW]})
            with self.assertRaises(ValueError): partner.read(p)

    @patch.object(partner,"inspect")
    def test_existing_message_never_clicks(self, inspect):
        inspect.return_value={"verified":True,"messageVisible":True,"editorEmpty":True}
        h,before,after = Mock(),Mock(),Mock()
        with self.assertRaises(RuntimeError):
            partner.send(h,"frame",ROW,before,after)
        h.frame.assert_not_called()
        before.assert_not_called()
        after.assert_not_called()

    @patch.object(partner,"inspect")
    def test_fence_survives_failed_click(self, inspect):
        events=[]
        inspect.return_value={"verified":True,"messageVisible":False,"editorEmpty":True}
        h=Mock()
        def frame(*args):
            if not events:
                events.append("draft")
                return {"prepared":True}
            self.assertEqual(events,["draft","durable-fence"])
            events.append("click")
            raise RuntimeError("uncertain")
        h.frame.side_effect=frame
        with self.assertRaises(RuntimeError):
            partner.send(h,"frame",ROW,lambda:events.append("durable-fence"),lambda s:events.append("receipt"))
        self.assertEqual(events,["draft","durable-fence","click"])

    @patch.object(partner,"inspect")
    def test_only_verified_receipt_marks_sent(self, inspect):
        events=[]
        inspect.side_effect=[
            {"verified":True,"messageVisible":False,"editorEmpty":True},
            {"verified":True,"messageVisible":True,"editorEmpty":True,"failure":False,"responseTail":""}
        ]
        h=Mock()
        h.frame.side_effect=[{"prepared":True},{"clicked":True}]
        h.wait_for.side_effect=lambda f:f()
        partner.send(h,'frame',ROW,lambda:events.append("fence"),lambda s:events.append("receipt"))
        self.assertEqual(events,["fence","receipt"])
