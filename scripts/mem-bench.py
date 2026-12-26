#!/usr/bin/env python3
from __future__ import annotations

import argparse
import json
import math
import os
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
from http.client import HTTPConnection, HTTPException
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
PREFIX = "-Dsuwayomi.tachidesk.config.server."
ABOUT = "/api/v1/settings/about"
FIELDS = ("VmRSS", "Pss", "SwapPss", "VmSwap", "VmHWM", "VmSize", "Threads")
Sample = dict[str, float | int | None]


def arguments() -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Measure release Koma memory and boot time"
    )
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--binary", type=Path, help="use an existing executable")
    mode.add_argument("--build", action="store_true", help="build with Cargo (default)")
    parser.add_argument(
        "--no-default-features",
        action="store_true",
        help="build with the system allocator",
    )
    parser.add_argument(
        "--seed-from",
        type=Path,
        help="copy extensions and database files from a stopped rootDir "
        "(Koma listens on all interfaces, use non-sensitive data)",
    )
    parser.add_argument(
        "--port", type=int, default=0, help="default: free loopback port"
    )
    parser.add_argument("--idle-wait", type=float, default=5.0, metavar="SECONDS")
    parser.add_argument(
        "--warm-restart",
        action=argparse.BooleanOptionalAction,
        default=True,
        help="restart on the same scratch root (default)",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="write JSON to stdout and the table to stderr",
    )
    args = parser.parse_args()
    if args.binary and args.no_default_features:
        parser.error("--no-default-features requires a Cargo build")
    if args.seed_from and not args.seed_from.is_dir():
        parser.error("--seed-from must be a directory")
    if not math.isfinite(args.idle_wait) or args.idle_wait < 0:
        parser.error("--idle-wait must be finite and nonnegative")
    if not 0 <= args.port <= 65535 or args.port == 4567:
        parser.error("pick a port from 0 to 65535 excluding 4567")
    return args


def build(system: bool, env: dict[str, str]) -> Path:
    cmd = [
        "cargo",
        "build",
        "--release",
        "--manifest-path",
        "app/Cargo.toml",
        "--bin",
        "koma-server",
        "--message-format=json-render-diagnostics",
    ]
    if system:
        cmd.append("--no-default-features")
    result = subprocess.run(
        cmd, cwd=REPO, env=env, check=True, stdout=subprocess.PIPE, text=True
    )
    for line in result.stdout.splitlines():
        msg = json.loads(line)
        if msg.get("executable") and msg["target"]["name"] == "koma-server":
            return Path(msg["executable"])
    raise RuntimeError("Cargo did not report the koma-server executable")


def seed(source: Path, root: Path) -> None:
    extensions = source / "extensions"
    if extensions.is_dir():
        shutil.copytree(extensions, root / "extensions")
    for path in source.glob("database.turso.db*"):
        if path.is_file():
            shutil.copyfile(path, root / path.name)


def available_port(requested: int) -> int:
    while True:
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", requested))
            port = int(sock.getsockname()[1])
            if port != 4567:
                return port


def sample(proc: subprocess.Popen[bytes], boot_ms: float | None = None) -> Sample:
    values: Sample = {"boot_ms": boot_ms}
    values.update((field, None) for field in FIELDS)
    if sys.platform == "linux":
        for name in ("status", "smaps_rollup"):
            try:
                path = Path(f"/proc/{proc.pid}/{name}")
                lines = path.read_text(errors="replace").splitlines()
            except (FileNotFoundError, PermissionError):
                continue
            for line in lines:
                key, _, value = line.partition(":")
                if key in FIELDS:
                    values[key] = int(value.split()[0])
    if proc.poll() is not None:
        raise RuntimeError(f"server exited with status {proc.returncode}")
    return values


def request(port: int, path: str, query: str | None = None) -> bytes:
    http = HTTPConnection("127.0.0.1", port, timeout=10)
    try:
        if query is not None:
            http.request(
                "POST",
                path,
                json.dumps({"query": query}),
                {"Content-Type": "application/json"},
            )
        else:
            http.request("GET", path)
        response = http.getresponse()
        body = response.read()
        if response.status != 200 and (path != "/" or response.status != 404):
            raise RuntimeError(f"{path} returned HTTP {response.status}")
        return body
    finally:
        http.close()


def ready(proc: subprocess.Popen[bytes], port: int, start: float) -> float:
    while time.perf_counter() - start < 120:
        if proc.poll() is not None:
            raise RuntimeError(f"server exited with status {proc.returncode}")
        try:
            body = request(port, ABOUT)
        except ConnectionRefusedError:
            time.sleep(0.001)
            continue
        elapsed = time.perf_counter() - start
        if not json.loads(body).get("name"):
            raise RuntimeError("invalid server about response")
        return round(elapsed * 1000, 3)
    raise TimeoutError("server was not ready within 120 seconds")


def workload(port: int) -> None:
    request(port, ABOUT)
    for query in (
        "{ aboutServer { name } }",
        "{ extensions { totalCount nodes { pkgName name versionName } } }",
        "{ sources { totalCount nodes { id name lang } } }",
    ):
        result = json.loads(request(port, "/api/graphql", query))
        if result.get("errors") or not result.get("data"):
            raise RuntimeError(f"GraphQL failed for {query}: {result.get('errors')}")
    request(port, "/")


def run(
    binary: Path, env: dict[str, str], port: int, idle: float | None
) -> dict[str, Sample]:
    cmd = [
        str(binary),
        env["JAVA_TOOL_OPTIONS"],
        f"{PREFIX}ip=127.0.0.1",
        f"{PREFIX}initialOpenInBrowserEnabled=false",
        f"{PREFIX}webUIEnabled=false",
        f"{PREFIX}globalUpdateInterval=0.0",
        f"{PREFIX}backupInterval=0",
    ]
    start = time.perf_counter()
    proc = subprocess.Popen(cmd, cwd=env["TMPDIR"], env=env, stdout=sys.stderr)
    try:
        boot = sample(proc, ready(proc, port, start))
        if idle is None:
            return {"warm": boot}
        workload(port)
        active = sample(proc)
        time.sleep(idle)
        return {"cold": boot, "active": active, "idle": sample(proc)}
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=10)
            except subprocess.TimeoutExpired as exc:
                proc.kill()
                proc.wait()
                raise RuntimeError("server required SIGKILL") from exc
            if proc.returncode not in (0, -signal.SIGTERM):
                raise RuntimeError(f"shutdown failed with status {proc.returncode}")


def report(samples: dict[str, Sample], idle: float, as_json: bool) -> None:
    stream = sys.stderr if as_json else sys.stdout
    print(f"Memory in KiB, idle wait {idle:g}s, - = unavailable", file=stream)
    print(
        f"{'Phase':<8}{'Boot ms':>10}" + "".join(f"{k:>10}" for k in FIELDS),
        file=stream,
    )
    for phase, data in samples.items():
        row = "".join(f"{v if v is not None else '-':>10}" for v in data.values())
        print(f"{phase:<8}{row}", file=stream)
    if as_json:
        print(
            json.dumps(
                {"memory_unit": "KiB", "idle_seconds": idle, "phases": samples},
                indent=2,
            )
        )


def main() -> None:
    args = arguments()
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    with tempfile.TemporaryDirectory(prefix="koma-mem-") as temp:
        root = Path(temp).resolve() / "root"
        root.mkdir()
        env = dict(
            os.environ,
            TEMP=temp,
            TMP=temp,
            TMPDIR=temp,
            JAVA_TOOL_OPTIONS=f"{PREFIX}rootDir={root}",
        )
        binary = (
            args.binary.resolve()
            if args.binary
            else build(args.no_default_features, env)
        )
        if args.seed_from:
            seed(args.seed_from, root)
        port = available_port(args.port)
        env["PORT"] = str(port)
        samples = run(binary, env, port, args.idle_wait)
        if args.warm_restart:
            samples.update(run(binary, env, port, None))
        report(samples, args.idle_wait, args.json)


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        sys.exit(130)
    except (
        HTTPException,
        OSError,
        RuntimeError,
        ValueError,
        subprocess.CalledProcessError,
    ) as error:
        sys.exit(f"mem-bench: {error}")
