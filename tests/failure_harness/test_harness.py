import errno
import os
import tempfile
import unittest
import urllib.error
import urllib.request
from pathlib import Path

from harness import AuthorizationFixture, FailureHarness, RestartProbe, cancellation_outcome


class FailureHarnessTests(unittest.TestCase):
    def make_harness(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        harness = FailureHarness(Path(temp.name))
        harness.create_fixture()
        return harness

    def test_external_lock_is_controlled_and_user_data_survives(self):
        harness = self.make_harness()
        before = harness.snapshot()
        with harness.external_lock() as lock:
            self.assertTrue(lock.exists())
        self.assertFalse(lock.exists())
        harness.assert_user_data_preserved(before)

    def test_interrupted_network_resets_connection(self):
        harness = self.make_harness()
        with harness.interrupted_network() as url:
            with self.assertRaises((OSError, urllib.error.URLError)):
                urllib.request.urlopen(url, timeout=2)

    @unittest.skipUnless(os.path.exists("/dev/full"), "/dev/full indisponível")
    def test_disk_full_probe_returns_enospc_without_filling_disk(self):
        harness = self.make_harness()
        with self.assertRaises(OSError) as raised:
            harness.write_probe(harness.disk_full_target(), b"x" * 4096)
        self.assertEqual(raised.exception.errno, errno.ENOSPC)

    def test_stale_plan_is_rejected_after_native_state_changes(self):
        harness = self.make_harness()
        plan = harness.attest_plan()
        harness.validate_plan(plan)
        harness.mutate_native_state()
        with self.assertRaisesRegex(ValueError, "plano obsoleto"):
            harness.validate_plan(plan)

    def test_authorization_denial_fixture_is_distinct(self):
        policy = AuthorizationFixture(allowed={"update"}, denied={"install"})
        self.assertEqual(policy.authorize("update"), "authorized")
        self.assertEqual(policy.authorize("install"), "denied")
        self.assertEqual(policy.authorize("remove"), "challenge_required")

    def test_cancellation_only_acts_in_supported_phases(self):
        self.assertEqual(cancellation_outcome("queued", "before_provider_start"), "cancelled")
        self.assertEqual(cancellation_outcome("provider_transaction", "before_provider_start"), "rejected")
        self.assertEqual(cancellation_outcome("provider_transaction", "cooperative"), "deferred")
        self.assertEqual(cancellation_outcome("provider_transaction", "not_supported"), "rejected")

    def test_restart_probe_recovers_without_marking_success(self):
        harness = self.make_harness()
        probe = RestartProbe(harness.root)
        self.addCleanup(probe.stop)
        probe.start()
        probe.kill()
        first = probe.restart_count()
        probe.start()
        probe.stop()
        self.assertEqual(first, 1)
        self.assertEqual(probe.restart_count(), 2)
        self.assertFalse((harness.root / "success").exists())


if __name__ == "__main__":
    unittest.main()
