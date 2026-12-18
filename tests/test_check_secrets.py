"""Unit tests for the pre-commit archive secret scanner."""

import importlib.util
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("check_secrets", ROOT / "lib/check_secrets.py")
CHECK_SECRETS = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CHECK_SECRETS)


class SecretScannerTests(unittest.TestCase):
    def test_detects_private_keys_and_provider_tokens(self):
        # Assemble synthetic tokens dynamically so repository secret scanners stay clean.
        samples = [
            b"-----BEGIN " + b"PRIVATE KEY-----",
            b"-----BEGIN " + b"OPENSSH PRIVATE KEY-----",
            b"-----BEGIN " + b"PGP PRIVATE KEY BLOCK-----",
            b"token=" + b"ghp_" + b"A1b2C3" * 6,
            b"token=" + b"github_pat_" + b"a1B2_" * 9,
            b"token=" + b"glpat-" + b"Ab12_-" * 4,
            b"token=" + b"glrt-" + b"Xy98_-" * 4,
            b"aws=" + b"AKIA" + b"0123456789ABCDEF",
            b"aws=" + b"ASIA" + b"FEDCBA9876543210",
            b"gcp=" + b"AIza" + b"0123456789abcdefABCDEF_-0123456789a",
            b"openai=" + b"sk-" + b"proj-" + b"AbCdEf0123456789_-" * 2,
            b"anthropic=" + b"sk-" + b"ant-api03-" + b"AbCdEf0123456789_-" * 2,
            b"stripe=" + b"sk_" + b"live_" + b"0123456789abcdefghijklmn",
            b"stripe=" + b"rk_" + b"live_" + b"0123456789abcdefghijklmn",
            b"slack=" + b"xoxb-" + b"1234567890-abcdef12345",
            b"postgres://" + b"appuser:" + b"s3cr3tP4ssw0rd@db.example.test:5432/app",
            b"mongodb+srv://" + b"svc:" + b"r3alT0k3n99@cluster.example.test/prod",
            b"redis://" + b"default:" + b"k9m2p5q8w1z4@cache.example.test:6379/0",
            b"eyJhbGciOiJIUzI1NiJ9." + b"eyJzdWIiOiJ1c2VyLTEyMyJ9." + b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk",
            b"Authorization: Bearer " + b"t0k3nValueWithMoreThan20Chars",
            b'gcp="' + b"AIza" + b"0123456789abcdefABCDEF_-0123456789" + b'-"',
            b'token="' + b"glpat-" + b"Ab12_" * 3 + b"Ab12-" + b'"',
            b"redis://" + b":" + b"k9m2p5q8w1z4@cache.example.test:6379/0",
            b"postgresql://" + b"app:" + b"pa$$w0rd123@db.example.test/app",
        ]
        for sample in samples:
            with self.subTest(sample=sample[:24]):
                self.assertTrue(CHECK_SECRETS.contains_secret(sample))

    def test_ignores_common_non_secrets_and_placeholders(self):
        samples = [
            b"commit 62cf087f1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d",
            b"https://github.com/example/project",
            b"pk_" + b"live_" + b"0123456789abcdefghijklmn",
            b"sk_" + b"test_" + b"0123456789abcdefghijklmn",
            b"postgres://appuser:password@localhost:5432/app",
            b"postgres://appuser:changeme@localhost:5432/app",
            b"postgres://appuser:${DB_PASSWORD}@db.example.test:5432/app",
            b"mysql://appuser:<password>@db.example.test:3306/app",
            b"postgres://appuser:$DB_PASSWORD@db.example.test:5432/app",
            b"redis://:${REDIS_PASSWORD}@cache.example.test:6379/0",
            b"Authorization: Bearer <your-token-here>",
            b"Authorization: Bearer ${API_TOKEN}",
            b"Authorization: Bearer short",
            b"sk-short-value",
            b"-----BEGIN PUBLIC KEY-----",
            b"Ordinary workspace note about API authentication.",
        ]
        for sample in samples:
            with self.subTest(sample=sample):
                self.assertFalse(CHECK_SECRETS.contains_secret(sample))


if __name__ == "__main__":
    unittest.main()
