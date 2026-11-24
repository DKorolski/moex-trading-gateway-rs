#!/usr/bin/env python3
"""Root-owned read-only systemd capture, not a launcher/stop/recovery tool.

start EXPECTED_IDENTITY EXPECTED_SHA UNIT HARD_EXIT_DEADLINE_MS NEW_CAPTURE_DIR
finish CAPTURE_DIR

Retain the printed capture SHA independently. Never self-pin observer files.
Native Linux qualification is a separate gate; no privileges are simulated here.
"""
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import stat
import subprocess
import sys
import time

MAX = 2 * 1024 * 1024

def require(ok, why):
    if not ok:
        raise ValueError(why)

def digest(data):
    return hashlib.sha256(data).hexdigest()

def encoded(value):
    return json.dumps(value, sort_keys=True, ensure_ascii=False, separators=(",", ":")).encode()

def protected(path, directory=False):
    path = Path(path).absolute()
    for part in (path, *path.parents):
        meta = part.lstat()
        require(not stat.S_ISLNK(meta.st_mode) and meta.st_uid == 0
                and not meta.st_mode & 0o022, "unprotected root capture path")
    require(path.is_dir() if directory else path.is_file(), "capture path type")
    return path

def read(path):
    path = protected(path)
    require(path.stat().st_size <= MAX, "capture file bound")
    return path.read_bytes()

def write_new(path, value):
    protected(path.parent, True)
    data = encoded(value) + b"\n"
    require(len(data) <= MAX, "capture bound")
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    with os.fdopen(fd, "wb") as stream:
        stream.write(data)
        stream.flush()
        os.fsync(stream.fileno())
    fd = os.open(path.parent, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)
    require(read(path) == data, "capture readback")
    return digest(data)

PROPS = ("InvocationID", "MainPID", "ControlPID", "ExecMainPID", "ExecMainCode",
         "ExecMainStartTimestampMonotonic", "Type", "Restart",
         "ExecMainStatus", "ExecMainExitTimestampMonotonic", "ControlGroup", "ActiveState",
         "Delegate", "User", "CapabilityBoundingSet", "NoNewPrivileges")

def show(unit):
    require(re.fullmatch(r"[A-Za-z0-9_.@-]{1,120}\.service", unit), "unit name")
    data = subprocess.check_output(["/usr/bin/systemctl", "show", unit,
        "--property=" + ",".join(PROPS)], timeout=10).decode()
    result = dict(row.split("=", 1) for row in data.splitlines())
    require(set(PROPS) <= result.keys(), "incomplete systemd properties")
    require(result["Delegate"] == "no" and result["NoNewPrivileges"] == "yes",
            "observer may not escape/write capture")
    require(result["Type"] in ("simple", "exec") and result["Restart"] == "no", "one direct invocation")
    return result

def boot():
    return Path("/proc/sys/kernel/random/boot_id").read_text().strip()

def exit_realtime_us(unit):
    # Typed CLOCK_REALTIME value from the manager, not a reconstructed UTC
    # timestamp that would accumulate wall/monotonic drift over a long soak.
    path = shlex.split(subprocess.check_output(["/usr/bin/busctl", "call",
        "org.freedesktop.systemd1", "/org/freedesktop/systemd1",
        "org.freedesktop.systemd1.Manager", "GetUnit", "s", unit], timeout=10).decode())
    require(len(path) == 2 and path[0] == "o" and path[1].startswith("/org/freedesktop/systemd1/unit/"), "unit bus path")
    value = shlex.split(subprocess.check_output(["/usr/bin/busctl", "get-property",
        "org.freedesktop.systemd1", path[1], "org.freedesktop.systemd1.Service",
        "ExecMainExitTimestamp"], timeout=10).decode())
    require(len(value) == 2 and value[0] == "t" and value[1].isdigit(), "typed actual exit timestamp")
    return int(value[1])

def cgroup_path(name):
    require(name.startswith("/") and name != "/" and ".." not in name.split("/"), "cgroup path")
    path = Path("/sys/fs/cgroup") / name.lstrip("/")
    require(Path("/sys/fs/cgroup/cgroup.controllers").is_file(), "cgroup v2 required")
    # Kernel-owned tree; an absent leaf after stop is a removed empty cgroup.
    cursor = path
    while cursor != Path("/sys/fs/cgroup"):
        require(not cursor.is_symlink(), "cgroup symlink")
        cursor = cursor.parent
    return path

def start(expected_file, expected_sha, unit, deadline, target):
    expected_bytes = read(expected_file)
    require(re.fullmatch(r"[a-f0-9]{64}", expected_sha) and digest(expected_bytes) == expected_sha,
            "independent expected identity pin")
    identity = json.loads(expected_bytes)
    require(identity["schema"] == "finam.shadow.separated-run-identity.v1"
            and identity["capture_kind"] == "native_systemd"
            and identity["collector_sha256"] == digest(Path(__file__).read_bytes()), "expected native identity/collector")
    now, mono = time.time_ns() // 1000000, time.monotonic_ns() // 1000
    require(now < deadline <= now + 86415000, "explicit hard exit deadline")
    before = show(unit)
    pid = int(before["MainPID"])
    require(pid > 0 and before["ActiveState"] == "active"
            and re.fullmatch(r"[a-f0-9]{32}", before["InvocationID"]), "live invocation")
    proc = Path("/proc") / str(pid)
    status = dict(row.split(":", 1) for row in (proc / "status").read_text().splitlines())
    uid = [int(x) for x in status["Uid"].split()]
    require(len(uid) == 4 and uid[0] > 0 and len(set(uid)) == 1, "nonroot observer uid")
    require(all(int(status[k].strip(), 16) == 0 for k in ("CapEff", "CapPrm", "CapInh", "CapAmb")),
            "observer capabilities")
    with (proc / "exe").open("rb") as stream:
        hasher = hashlib.sha256()
        for chunk in iter(lambda: stream.read(65536), b""):
            hasher.update(chunk)
        elf = hasher.hexdigest()
    require(elf == identity["elf_sha256"], "actual process ELF pin")
    cg = before["ControlGroup"]
    cgroup_path(cg)
    require(f"0::{cg}" in (proc / "cgroup").read_text().splitlines(), "actual process cgroup")
    require(show(unit) == before, "invocation changed during start capture")
    target = Path(target).absolute()
    protected(target.parent, True)
    target.mkdir(mode=0o700)
    value = dict(schema="finam.shadow.separated-capture-start.v1", expected_identity=identity,
        expected_identity_file_sha256=expected_sha, observer_pid=pid, observer_uid=uid[0],
        unit=unit, invocation_id=before["InvocationID"], cgroup=cg, boot_id=boot(),
        anchor_at_ms=now, anchor_mono_us=mono, hard_exit_deadline_ms=deadline)
    value["main_start_mono_us"] = int(before["ExecMainStartTimestampMonotonic"])
    require(value["main_start_mono_us"] > 0, "main process start timestamp")
    sha = write_new(target / "start.json", value)
    return dict(status="START_CAPTURE_RETAINED", sha256=sha)

def finish(target):
    target = protected(target, True)
    value = json.loads(read(target / "start.json"))
    require(value["schema"] == "finam.shadow.separated-capture-start.v1"
            and boot() == value["boot_id"]
            and value["expected_identity"]["collector_sha256"] == digest(Path(__file__).read_bytes()),
            "same retained start/boot/collector")
    info = show(value["unit"])
    require(info["InvocationID"] == value["invocation_id"]
            and int(info["ExecMainStartTimestampMonotonic"]) == value["main_start_mono_us"]
            and int(info["ExecMainPID"]) == value["observer_pid"]
            and info["MainPID"] == "0" and info["ControlPID"] == "0"
            and info["ActiveState"] in ("inactive", "failed")
            and int(info["ExecMainCode"]) == 1 and int(info["ExecMainStatus"]) == 2,
            "actual terminal invocation/exit")
    cg = cgroup_path(value["cgroup"])
    require(not cg.exists() or dict(row.split() for row in (cg / "cgroup.events").read_text().splitlines())
            .get("populated") == "0", "cgroup descendants still populated")
    exit_us = int(info["ExecMainExitTimestampMonotonic"])
    require(exit_us >= value["anchor_mono_us"], "actual exit timestamp")
    exited = exit_realtime_us(value["unit"]) // 1000
    require(exited >= value["anchor_at_ms"], "actual exit realtime chronology")
    require(exited <= value["hard_exit_deadline_ms"], "late actual exit")
    journal = subprocess.check_output(["/usr/bin/journalctl", "--no-pager", "--output=json", "--lines=64",
        "_SYSTEMD_INVOCATION_ID=" + value["invocation_id"], "_PID=" + str(value["observer_pid"]),
        "_TRANSPORT=stdout"], timeout=15)
    require(len(journal) <= MAX, "journal bound")
    messages = []
    for line in journal.splitlines():
        row = json.loads(line)
        require(row["_SYSTEMD_INVOCATION_ID"] == value["invocation_id"]
                and row["_PID"] == str(value["observer_pid"]), "journal invocation/PID")
        msg = row.get("MESSAGE")
        if isinstance(msg, str):
            try:
                parsed = json.loads(msg)
            except ValueError:
                continue
            if parsed.get("schema") == "finam.shadow.separated-entry-result.v1":
                messages.append(msg)
    require(len(messages) == 1, "missing/duplicate retained stdout receipt")
    require(show(value["unit"]) == info and boot() == value["boot_id"], "capture terminal race")
    capture = dict(schema="finam.shadow.separated-external-capture.v1", kind="native_systemd",
        collector_sha256=digest(Path(__file__).read_bytes()),
        expected_identity=value["expected_identity"], observer_pid=value["observer_pid"],
        observer_uid=value["observer_uid"], collector_uid=0, unit=value["unit"],
        invocation_id=value["invocation_id"], boot_id=value["boot_id"], actual_exit=2,
        signal=None, cgroup_empty=True, exited_at_ms=exited,
        hard_exit_deadline_ms=value["hard_exit_deadline_ms"], stdout=messages[0] + "\n")
    sha = write_new(target / "capture.json", capture)
    return dict(status="EXTERNAL_CAPTURE_RETAINED", capture_sha256=sha,
                note="Retain SHA independently; then run verify-separated-evidence. No native authority.")

def main(argv):
    require(sys.platform == "linux" and os.geteuid() == 0, "native Linux root collector required")
    if len(argv) == 6 and argv[0] == "start":
        return start(argv[1], argv[2], argv[3], int(argv[4]), argv[5])
    if len(argv) == 2 and argv[0] == "finish":
        return finish(argv[1])
    raise ValueError("usage: start EXPECTED_IDENTITY EXPECTED_SHA UNIT DEADLINE_MS NEW_DIR | finish DIR")

if __name__ == "__main__":
    try:
        print(json.dumps(main(sys.argv[1:]), sort_keys=True))
    except (ValueError, OSError, KeyError, subprocess.SubprocessError):
        sys.exit("capture_refused")
