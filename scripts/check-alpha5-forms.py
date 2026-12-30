"""Replay pinned 10-Q and 8-K receipts against an installed alpha.5 CLI, offline."""

import argparse
import hashlib
import json
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PINS = ROOT / "docs/release-campaign/alpha5-forms.json"
CACHE = ROOT / "corpus/sec/boot-barn-10-k-2026/taxonomy-cache"


def check(data, expected, label):
    actual = hashlib.sha256(data).hexdigest()
    if actual != expected:
        raise SystemExit(f"{label}: expected SHA-256 {expected}, got {actual}")


def validate(cli, work, pin, body, missing):
    name = pin["source"].rsplit("/", 1)[1]
    label = f"{pin['form']} {'without DEI DocumentType' if missing else 'original'}"
    expected = pin["missing_document_type"] if missing else pin
    check(body, expected["submission_sha256"], label)
    (work / name).write_bytes(body)
    run = subprocess.run(
        [*cli, "validate-filing", name, "--taxonomy-cache", "taxonomy-cache", "--json"],
        check=False,
        timeout=180,
        cwd=work,
        stdout=subprocess.PIPE,
    )
    if run.returncode != int(missing):
        raise SystemExit(f"{label}: unexpected exit {run.returncode}")
    result = json.loads(run.stdout)
    manifest = result["manifest"]
    if (
        manifest["filing"]["form"] != pin["form"]
        or len(manifest["documents"]) != pin["documents"]
    ):
        raise SystemExit(f"{label}: unexpected form or document count")
    report = result["report"]
    errors = [r["rule_id"] for r in report["findings"] if r["severity"] == "error"]
    if errors != (["SEC.REQUIRED_FACT.DEI_DOCUMENTTYPE"] if missing else []):
        raise SystemExit(f"{label}: unexpected errors {errors}")
    if (
        len(report["facts"]) != pin["facts"]
        or result["inline"]["primary"] != pin["primary"]
    ):
        raise SystemExit(f"{label}: fact count or primary changed")
    if result["inline"]["payload_sha256"] != expected["payload_sha256"]:
        raise SystemExit(f"{label}: wrong primary payload")
    if not missing and result["receipt"] != pin["receipt"]:
        raise SystemExit(f"{label}: changed validation receipt")
    check(run.stdout, expected["json_sha256"], f"{label} CLI output")
    print(f"{label}: {pin['facts']} facts, exit {run.returncode}")


def main():
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("cli", type=Path, help="installed xbrlkit-cli executable")
    args.add_argument(
        "submissions",
        type=Path,
        help="directory containing the two original .txt files",
    )
    args.add_argument(
        "--profile-root", type=Path, help="optional migrated profile root"
    )
    options = args.parse_args()
    cli = [options.cli.resolve(strict=True)]
    info = subprocess.run(
        [*cli, "--version"], check=False, timeout=30, stdout=subprocess.PIPE
    )
    if info.returncode != 0 or info.stdout.strip() != b"xbrlkit-cli 0.1.0-alpha.5":
        raise SystemExit("Expected the 0.1.0-alpha.5 CLI")
    print("CLI SHA-256", hashlib.sha256(cli[0].read_bytes()).hexdigest())
    if options.profile_root:
        cli.extend(["--profile-root", options.profile_root.resolve(strict=True)])
    pins = json.loads(PINS.read_bytes())
    if sorted(r["form"] for r in pins) != ["10-Q", "8-K"]:
        raise SystemExit("Expected one 10-Q and one 8-K receipt")
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        shutil.copytree(CACHE, work / "taxonomy-cache")
        for pin in pins:
            name = pin["source"].rsplit("/", 1)[1]
            body = (options.submissions / name).read_bytes()
            if len(body) != pin["bytes"]:
                raise SystemExit(f"{name}: wrong byte length")
            validate(cli, work, pin, body, False)
            filed_name = pin["primary"].replace(".htm", "_htm.xml").encode()
            marker = b"<FILENAME>" + filed_name + b"\n"
            if body.count(marker) != 1:
                raise SystemExit(f"{name}: expected one embedded filed instance")
            member = body.partition(marker)[2].partition(b"</DOCUMENT>")[0]
            xml = member.partition(b"<XML>\n")[2].partition(b"\n</XML>")[0].strip()
            check(xml, pin["filed_xml_sha256"], f"{name} filed XML")
            key = b'name="dei:DocumentType"'
            if body.count(key) != 1:
                raise SystemExit(f"{name}: expected one DocumentType fact")
            changed = body.replace(key, b'name="aapl:DocumentType"')
            validate(cli, work, pin, changed, True)


if __name__ == "__main__":
    main()
