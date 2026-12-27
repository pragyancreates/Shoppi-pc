"""Make a runner-local Ed25519 identity and a signed notice for this test run."""
import base64
import hashlib
import os
from pathlib import Path
import sys
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

secret = Path(os.environ["RUNNER_TEMP"]) / "disposable-update-key"
if sys.argv[1] == "generate":
    key = Ed25519PrivateKey.generate()
    with secret.open("xb") as f:
        f.write(key.private_bytes_raw())
    with open(os.environ["GITHUB_ENV"], "a", encoding="utf8") as env:
        print("SHOPPI_UPDATE_KEY=" + base64.b64encode(key.public_key().public_bytes_raw()).decode(), file=env)
else:
    key = Ed25519PrivateKey.from_private_bytes(secret.read_bytes())
    secret.unlink()
    platform = "windows-x64" if os.name == "nt" else "linux-x64"
    package, = Path("packages").glob("Shoppi-0.1.1.*")
    body = package.read_bytes()
    message = f"{platform} 0.1.1 {len(body)} {hashlib.sha256(body).hexdigest()}".encode()
    notice = message + b" " + base64.b64encode(key.sign(message))
    Path("packages", platform + ".txt").write_bytes(notice)
