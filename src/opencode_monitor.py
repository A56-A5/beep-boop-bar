#!/usr/bin/env python3

from __future__ import annotations

import ctypes
import ctypes.util
import json
import os
import re
import selectors
import sqlite3
import struct
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass
from pathlib import Path

from state_manager import HIDDEN, IndicatorState, StateManager


IN_CLOSE_WRITE = 0x00000008
IN_CREATE = 0x00000100
IN_DELETE = 0x00000200
IN_MOVED_TO = 0x00000080
IN_ATTRIB = 0x00000004
IN_MODIFY = 0x00000002
DB_EVENTS = IN_CLOSE_WRITE | IN_CREATE | IN_DELETE | IN_MOVED_TO | IN_ATTRIB | IN_MODIFY
PROCESS_DISCOVERY_INTERVAL = 2.0
REFRESH_MIN_INTERVAL = 1.0
QUESTION_CACHE_TTL = 3.0
DONE_WINDOW_MS = 5 * 60 * 1000
TOOL_ACTIVITY = {
    "read": "reading",
    "glob": "reading",
    "grep": "reading",
    "webfetch": "walking",
    "websearch": "reading",
    "edit": "writing",
    "write": "writing",
    "apply_patch": "writing",
    "patch": "writing",
    "bash": "running-commands",
    "task": "using-tool",
    "skill": "using-tool",
    "todowrite": "using-tool",
}
TEST_COMMAND_RE = re.compile(
    r"\b(pytest|unittest|npm (run )?test|bun test|cargo test|go test|make test|vitest|jest|rspec|bats|ctest)\b",
    re.IGNORECASE,
)
DEPLOY_COMMAND_RE = re.compile(
    r"\b(git push|deploy|publish|release)\b",
    re.IGNORECASE,
)
BUFFERING_COMMAND_RE = re.compile(
    r"\b(curl|wget|pip install|npm install|pnpm install|bun install|yay -S|paru -S|pacman -S|apt install|docker pull|git fetch)\b",
    re.IGNORECASE,
)
WALKING_COMMAND_RE = re.compile(
    r"\b(git clone|rsync|scp)\b",
    re.IGNORECASE,
)
SESSION_FRESH_WINDOW_MS = 15 * 60 * 1000
LOG_TAIL_BYTES = 1_048_576
RUN_PATTERN = re.compile(r"\brun=([0-9A-Za-z]+)")
SESSION_PATTERN = re.compile(r"\b(?:session\.id|id)=(ses_[0-9A-Za-z]+)")
PERMISSION_ASKED_EVENTS = {"permission.asked", "permission.updated", "permission.v2.asked"}
PERMISSION_REPLIED_EVENTS = {"permission.replied", "permission.v2.replied"}
PERMISSION_ASK_RE = re.compile(
    r"message=asking id=(per_[0-9A-Za-z]+) permission=\S+ patterns=(.*)$"
)
PERMISSION_REPLIED_RE = re.compile(r"message=replied requestID=(per_[0-9A-Za-z]+)")
EVALUATED_PATTERN_RE = re.compile(r'pattern="([^"]*)"|pattern=(\S+)')
IGNORED_SUBCOMMANDS = {
    "attach",
    "completion",
    "db",
    "debug",
    "export",
    "github",
    "import",
    "mcp",
    "models",
    "plugin",
    "pr",
    "providers",
    "run",
    "serve",
    "session",
    "stats",
    "uninstall",
    "upgrade",
    "web",
}


@dataclass(frozen=True)
class ServerConfig:
    hostname: str
    port: int

    @property
    def base_url(self) -> str:
        return f"http://{self.hostname}:{self.port}"


class InotifyWatcher:
    def __init__(self, directory: Path) -> None:
        libc_name = ctypes.util.find_library("c")
        if not libc_name:
            raise RuntimeError("libc not found")
        self.libc = ctypes.CDLL(libc_name, use_errno=True)
        self.fd = self.libc.inotify_init1(os.O_NONBLOCK | os.O_CLOEXEC)
        if self.fd < 0:
            raise OSError(ctypes.get_errno(), "inotify_init1 failed")
        self.directory = directory
        watch = self.libc.inotify_add_watch(self.fd, os.fsencode(str(directory)), DB_EVENTS)
        if watch < 0:
            err = ctypes.get_errno()
            os.close(self.fd)
            raise OSError(err, f"inotify_add_watch failed for {directory}")

    def fileno(self) -> int:
        return self.fd

    def drain(self) -> bool:
        changed = False
        while True:
            try:
                payload = os.read(self.fd, 4096)
            except BlockingIOError:
                break
            if not payload:
                break
            offset = 0
            while offset + 16 <= len(payload):
                _wd, _mask, _cookie, name_len = struct.unpack_from("iIII", payload, offset)
                name_start = offset + 16
                name_end = name_start + name_len
                raw_name = payload[name_start:name_end].split(b"\0", 1)[0]
                name = raw_name.decode("utf-8", errors="ignore")
                if name.startswith("opencode.db"):
                    changed = True
                offset = name_end
        return changed

    def close(self) -> None:
        os.close(self.fd)


class ApiEventWatcher(threading.Thread):
    def __init__(self, config: ServerConfig, wake_fd: int) -> None:
        super().__init__(daemon=True)
        self.config = config
        self.wake_fd = wake_fd
        self.stop_event = threading.Event()
        self.available = False
        self._lock = threading.Lock()
        self._pending_permissions: dict[str, set[str]] = {}

    def stop(self) -> None:
        self.stop_event.set()

    def poke(self) -> None:
        try:
            os.write(self.wake_fd, b"1")
        except OSError:
            pass

    def pending_sessions(self) -> set[str]:
        with self._lock:
            return set(self._pending_permissions)

    def _track(self, line: bytes) -> None:
        try:
            payload = json.loads(line[5:].decode("utf-8")).get("payload")
        except (ValueError, UnicodeDecodeError):
            return
        if not isinstance(payload, dict):
            return
        kind = payload.get("type")
        properties = payload.get("properties")
        if not isinstance(properties, dict):
            return
        session_id = properties.get("sessionID")
        if not isinstance(session_id, str) or not session_id:
            return
        request_id = properties.get("requestID") or properties.get("permissionID") or properties.get("id")
        request_id = str(request_id) if request_id else session_id

        with self._lock:
            if kind in PERMISSION_ASKED_EVENTS:
                self._pending_permissions.setdefault(session_id, set()).add(request_id)
            elif kind in PERMISSION_REPLIED_EVENTS:
                entries = self._pending_permissions.get(session_id)
                if entries is not None:
                    entries.discard(request_id)
                    if not entries:
                        self._pending_permissions.pop(session_id, None)

    def run(self) -> None:
        while not self.stop_event.is_set():
            request = urllib.request.Request(
                f"{self.config.base_url}/global/event",
                headers={"Accept": "text/event-stream"},
            )
            try:
                with urllib.request.urlopen(request, timeout=3) as response:
                    self.available = True
                    self.poke()
                    for line in response:
                        if self.stop_event.is_set():
                            return
                        if line.startswith(b"data:"):
                            self._track(line)
                            self.poke()
            except Exception:
                if self.available:
                    self.available = False
                    self.poke()
                with self._lock:
                    self._pending_permissions.clear()
                self.stop_event.wait(5)


class OpenCodeMonitor:
    def __init__(self, state_manager: StateManager) -> None:
        self.state_manager = state_manager
        self.db_path = Path.home() / ".local/share/opencode/opencode.db"
        self.db_dir = self.db_path.parent
        self.opencode_config = Path.home() / ".config/opencode/opencode.json"
        self.server_config = self._load_server_config()
        self.selector = selectors.DefaultSelector()
        self.pidfds: dict[int, int] = {}
        self.wake_r, self.wake_w = os.pipe2(os.O_NONBLOCK | os.O_CLOEXEC)
        self.api_watcher = ApiEventWatcher(self.server_config, self.wake_w)
        self.log_path = Path.home() / ".local/share/opencode/log/opencode.log"
        self._log_inode: int | None = None
        self._log_offset = 0
        self._log_partial = b""
        self._run_sessions: dict[str, str] = {}
        # per_ id -> session id (insertion-ordered)
        self._pending_perms: dict[str, str] = {}
        # per_ id -> permission patterns from the ask line
        self._pending_perm_patterns: dict[str, list[str]] = {}
        # run -> ordered per_ ids asked under that run
        self._run_pending_perms: dict[str, list[str]] = {}
        self._question_sessions: set[str] = set()
        self._question_sessions_at = 0.0

    def _load_server_config(self) -> ServerConfig:
        hostname = "127.0.0.1"
        port = 4096
        try:
            payload = json.loads(self.opencode_config.read_text(encoding="utf-8"))
        except (FileNotFoundError, json.JSONDecodeError):
            return ServerConfig(hostname, port)

        server = payload.get("server", {})
        if isinstance(server, dict):
            hostname = str(server.get("hostname", hostname))
            try:
                port = int(server.get("port", port))
            except (TypeError, ValueError):
                port = 4096
        return ServerConfig(hostname, port)

    def _request_json(self, path: str, params: dict[str, str] | None = None) -> object:
        url = f"{self.server_config.base_url}{path}"
        if params:
            url = f"{url}?{urllib.parse.urlencode(params)}"
        with urllib.request.urlopen(url, timeout=1) as response:
            return json.loads(response.read().decode("utf-8"))

    def _collect_session_ids(self, items: object) -> set[str]:
        if isinstance(items, dict):
            items = list(items.values())
        if not isinstance(items, list):
            return set()

        session_ids: set[str] = set()
        for item in items:
            if not isinstance(item, dict):
                continue
            for key in ("sessionID", "session_id"):
                value = item.get(key)
                if isinstance(value, str) and value:
                    session_ids.add(value)
            session = item.get("session")
            if isinstance(session, dict):
                value = session.get("id")
                if isinstance(value, str) and value:
                    session_ids.add(value)
        return session_ids

    def _server_status(self) -> dict[str, str] | None:
        try:
            self._request_json("/global/health")
            statuses = self._request_json("/session/status")
            questions = self._request_json("/question")
            permissions = self._request_json("/permission")
        except Exception:
            return None

        if not isinstance(statuses, dict):
            statuses = {}

        waiting = self._collect_session_ids(questions) | self._collect_session_ids(permissions)
        colors: dict[str, str] = {}
        for session_id, raw_state in statuses.items():
            if not isinstance(session_id, str):
                continue
            state = raw_state if isinstance(raw_state, dict) else {}
            kind = state.get("type")
            if session_id in waiting:
                colors[session_id] = "yellow"
            elif kind == "busy":
                colors[session_id] = "thinking"
            elif kind == "retry":
                colors[session_id] = "waiting" if state.get("action") else "coffee"
            else:
                colors[session_id] = "green"

        for session_id in waiting:
            colors.setdefault(session_id, "yellow")
        return colors

    def _connect_db(self) -> sqlite3.Connection:
        connection = sqlite3.connect(f"file:{self.db_path}?mode=ro", uri=True, timeout=1)
        connection.row_factory = sqlite3.Row
        return connection

    def _query_exists(self, connection: sqlite3.Connection, query: str, parameters: tuple[object, ...] = ()) -> bool:
        return connection.execute(query, parameters).fetchone() is not None

    def _session_parents(self, connection: sqlite3.Connection) -> dict[str, str | None]:
        rows = connection.execute("select id, parent_id from session").fetchall()
        return {str(row[0]): (str(row[1]) if row[1] else None) for row in rows}

    def _root_session(self, session_id: str, parents: dict[str, str | None]) -> str:
        # Subagent questions live in child sessions; walk up to the top-level
        # session that a live instance is actually matched against.
        seen: set[str] = set()
        current = session_id
        while current not in seen:
            seen.add(current)
            parent = parents.get(current)
            if not parent:
                break
            current = parent
        return current

    def _db_pending_question_sessions(self, connection: sqlite3.Connection) -> set[str]:
        try:
            rows = connection.execute(
                """
                select distinct part.session_id
                from part
                join session on session.id = part.session_id
                where json_extract(part.data, '$.type') = 'tool'
                  and json_extract(part.data, '$.tool') = 'question'
                  and json_extract(part.data, '$.state.status') in ('pending', 'running')
                  and session.time_archived is null
                """
            ).fetchall()
        except sqlite3.Error:
            return set()
        return {str(row[0]) for row in rows}

    def _cached_question_sessions(self, connection: sqlite3.Connection) -> set[str]:
        now = time.monotonic()
        if now - self._question_sessions_at >= QUESTION_CACHE_TTL:
            self._question_sessions = self._db_pending_question_sessions(connection)
            self._question_sessions_at = now
        return self._question_sessions

    def _session_rows(self, connection: sqlite3.Connection) -> list[tuple[str, str, int]]:
        rows = connection.execute(
            """
            select id, directory, time_updated
            from session
            where parent_id is null
              and time_archived is null
            order by time_updated desc
            limit 200
            """
        ).fetchall()
        return [(str(row[0]), str(row[1] or ""), int(row[2] or 0)) for row in rows]

    def _match_sessions(self, cwds: list[str | None], rows: list[tuple[str, str, int]]) -> list[tuple[int, str | None]]:
        """Pair each live instance with a session: fresh cwd match first, then
        most recently updated, then any cwd match."""
        targets = [os.path.realpath(cwd) if cwd else None for cwd in cwds]
        used: set[str] = set()
        matched: list[tuple[int, str | None] | None] = [None] * len(cwds)
        cutoff = time.time() * 1000 - SESSION_FRESH_WINDOW_MS

        def claim(predicate) -> None:
            for instance_index, target in enumerate(targets):
                if matched[instance_index] is not None:
                    continue
                for row_index, (row_id, directory, updated) in enumerate(rows):
                    if row_id in used or not predicate(target, directory, updated):
                        continue
                    used.add(row_id)
                    matched[instance_index] = (row_index, row_id)
                    break

        claim(
            lambda target, directory, updated: target is not None
            and bool(directory)
            and os.path.realpath(directory) == target
            and updated >= cutoff
        )
        claim(lambda _target, _directory, _updated: True)
        claim(
            lambda target, directory, _updated: target is not None
            and bool(directory)
            and os.path.realpath(directory) == target
        )
        return [item if item is not None else (len(rows), None) for item in matched]

    def _db_session_color(self, connection: sqlite3.Connection, session_id: str) -> str:
        parameters = (session_id,)
        try:
            if self._query_exists(
                connection,
                """
                select 1
                from part
                where json_extract(data, '$.type') = 'tool'
                  and session_id = ?
                  and json_extract(data, '$.tool') = 'question'
                  and json_extract(data, '$.state.status') in ('pending', 'running')
                limit 1
                """,
                parameters,
            ):
                return "yellow"

            active_tool = connection.execute(
                """
                select json_extract(data, '$.tool'),
                       json_extract(data, '$.state.input.command')
                from part
                where json_extract(data, '$.type') = 'tool'
                  and session_id = ?
                  and json_extract(data, '$.tool') != 'question'
                  and json_extract(data, '$.state.status') in ('pending', 'running')
                order by time_updated desc
                limit 1
                """,
                parameters,
            ).fetchone()
            if active_tool is not None:
                tool_name, command = active_tool
                activity = TOOL_ACTIVITY.get(str(tool_name or ""), "using-tool")
                if activity == "running-commands" and isinstance(command, str):
                    if TEST_COMMAND_RE.search(command):
                        activity = "testing"
                    elif DEPLOY_COMMAND_RE.search(command):
                        activity = "deploy"
                    elif BUFFERING_COMMAND_RE.search(command):
                        activity = "buffering"
                    elif WALKING_COMMAND_RE.search(command):
                        activity = "walking"
                return activity

            latest = connection.execute(
                """
                select json_extract(data, '$.time.completed'),
                       json_extract(data, '$.error') is not null
                from message
                where session_id = ?
                  and json_extract(data, '$.role') = 'assistant'
                order by json_extract(data, '$.time.created') desc
                limit 1
                """,
                parameters,
            ).fetchone()
        except sqlite3.Error:
            return "green"

        if latest is None:
            return "green"
        completed, has_error = latest
        if completed is None:
            return "thinking"
        if has_error:
            return "error"
        try:
            completed_ms = int(completed)
        except (TypeError, ValueError):
            return "green"
        if int(time.time() * 1000) - completed_ms < DONE_WINDOW_MS:
            return "done"
        return "green"

    @staticmethod
    def _parse_ask_patterns(raw: str) -> list[str]:
        text = raw.strip()
        try:
            decoded = json.loads(text)
        except json.JSONDecodeError:
            return []
        if isinstance(decoded, str):
            try:
                decoded = json.loads(decoded)
            except json.JSONDecodeError:
                return []
        if isinstance(decoded, list):
            return [str(item) for item in decoded]
        return []

    @staticmethod
    def _eval_resolves_permission(patterns: list[str], evaluated: str) -> bool:
        if not patterns or not evaluated:
            return False
        eval_norm = evaluated.lstrip("/")
        if eval_norm in {pattern.lstrip("/") for pattern in patterns}:
            return True
        for pattern in patterns:
            pat = pattern.lstrip("/")
            if pat.endswith("*"):
                prefix = pat[:-1]
                if prefix and prefix in eval_norm:
                    return True
            elif pat and pat in eval_norm:
                return True
        return False

    def _clear_pending_perm(self, per_id: str) -> None:
        self._pending_perms.pop(per_id, None)
        self._pending_perm_patterns.pop(per_id, None)
        for run_perms in self._run_pending_perms.values():
            if per_id in run_perms:
                run_perms.remove(per_id)

    def _handle_log_line(self, line: str) -> None:
        run_match = RUN_PATTERN.search(line)
        if not run_match:
            return
        run = run_match.group(1)

        session_match = SESSION_PATTERN.search(line)
        if session_match:
            self._run_sessions[run] = session_match.group(1)

        replied = PERMISSION_REPLIED_RE.search(line)
        if replied:
            self._clear_pending_perm(replied.group(1))

        ask = PERMISSION_ASK_RE.search(line)
        if ask:
            per_id = ask.group(1)
            session_id = self._run_sessions.get(run)
            if session_id:
                self._pending_perms[per_id] = session_id
                self._pending_perm_patterns[per_id] = self._parse_ask_patterns(ask.group(2))
                run_perms = self._run_pending_perms.setdefault(run, [])
                if per_id not in run_perms:
                    run_perms.append(per_id)
            return

        # Parallel tools keep logging evaluated/loop lines while a permission
        # dialog is open. Only a matching evaluated pattern means the blocked
        # tool proceeded, i.e. that specific ask was answered.
        if "message=evaluated" in line:
            pattern_match = EVALUATED_PATTERN_RE.search(line)
            if not pattern_match:
                return
            evaluated = pattern_match.group(1)
            if evaluated is None:
                evaluated = pattern_match.group(2) or ""
            for per_id in list(self._run_pending_perms.get(run, ())):
                patterns = self._pending_perm_patterns.get(per_id, [])
                if self._eval_resolves_permission(patterns, evaluated):
                    self._clear_pending_perm(per_id)
                    break

    def _log_pending_sessions(self) -> set[str]:
        try:
            stats = self.log_path.stat()
        except OSError:
            return set(self._pending_perms.values())

        if self._log_inode != stats.st_ino:
            self._log_inode = stats.st_ino
            self._log_offset = max(0, stats.st_size - LOG_TAIL_BYTES)
            self._log_partial = b""
        if stats.st_size < self._log_offset:
            self._log_offset = 0
            self._log_partial = b""

        if stats.st_size > self._log_offset:
            try:
                with self.log_path.open("rb") as handle:
                    handle.seek(self._log_offset)
                    chunk = handle.read()
            except OSError:
                return set(self._pending_perms.values())
            self._log_offset += len(chunk)
            lines = (self._log_partial + chunk).split(b"\n")
            self._log_partial = lines.pop()
            for raw_line in lines:
                self._handle_log_line(raw_line.decode("utf-8", errors="ignore"))

        return set(self._pending_perms.values())

    def _session_has_active_tool(self, connection: sqlite3.Connection, session_id: str) -> bool:
        try:
            if self._query_exists(
                connection,
                """
                select 1
                from part
                where session_id = ?
                  and json_extract(data, '$.type') = 'tool'
                  and json_extract(data, '$.state.status') in ('pending', 'running')
                limit 1
                """,
                (session_id,),
            ):
                return True
            return self._query_exists(
                connection,
                """
                select 1
                from message
                where session_id = ?
                  and json_extract(data, '$.role') = 'assistant'
                  and json_extract(data, '$.time.completed') is null
                limit 1
                """,
                (session_id,),
            )
        except sqlite3.Error:
            return True

    def _drop_stale_permission_asks(self, connection: sqlite3.Connection, parents: dict[str, str | None]) -> None:
        """Reject finishes the tool without a matching evaluated line. Drop asks
        for sessions that are no longer executing anything so yellow can't stick."""
        for per_id, session_id in list(self._pending_perms.items()):
            roots = {session_id, self._root_session(session_id, parents)}
            if not any(self._session_has_active_tool(connection, sid) for sid in roots):
                self._clear_pending_perm(per_id)

    def _instance_colors(self, pids: list[int]) -> tuple[str, ...]:
        cwds = [self._proc_cwd(pid) for pid in pids]
        server_status = self._server_status()
        pending_permissions = self.api_watcher.pending_sessions() | self._log_pending_sessions()

        try:
            connection = self._connect_db()
        except sqlite3.Error:
            return tuple("green" for _ in pids)

        try:
            with connection:
                parents = self._session_parents(connection)
                self._drop_stale_permission_asks(connection, parents)
                pending_permissions = self.api_watcher.pending_sessions() | set(self._pending_perms.values())
                pending_roots = {
                    self._root_session(session_id, parents) for session_id in pending_permissions
                }
                question_roots = {
                    self._root_session(session_id, parents)
                    for session_id in self._cached_question_sessions(connection)
                }
                yellow_roots = {
                    self._root_session(session_id, parents)
                    for session_id, color in (server_status or {}).items()
                    if color == "yellow"
                }

                rows = self._session_rows(connection)
                matched = self._match_sessions(cwds, rows)
                matched.sort(key=lambda item: item[0])

                colors: list[str] = []
                for _index, session_id in matched:
                    if session_id is None:
                        colors.append("green")
                        continue

                    db_color = self._db_session_color(connection, session_id)
                    server_color = server_status.get(session_id) if server_status is not None else None

                    # The server only reports `busy` while the model is
                    # generating, so fall back to the durable DB to catch
                    # running tools and pending questions. Questions and
                    # permission prompts raised by subagents belong to child
                    # sessions, so their state is projected onto the root.
                    if (
                        session_id in pending_roots
                        or session_id in question_roots
                        or session_id in yellow_roots
                    ):
                        colors.append("yellow")
                    elif db_color not in ("green", "idle", "done", "error"):
                        colors.append(db_color)
                    elif server_color not in (None, "green", "idle"):
                        colors.append(server_color)
                    elif db_color in ("error", "done"):
                        colors.append(db_color)
                    elif server_color is not None:
                        colors.append(server_color)
                    else:
                        colors.append("green")
        except sqlite3.Error:
            return tuple("green" for _ in pids)
        finally:
            connection.close()

        return tuple(colors) if colors else tuple("green" for _ in pids)

    def snapshot(self) -> IndicatorState:
        pids = self._live_opencode_pids()
        if not pids:
            return HIDDEN
        return IndicatorState.from_colors(self._instance_colors(pids))

    def _proc_cwd(self, pid: int) -> str | None:
        try:
            return os.readlink(f"/proc/{pid}/cwd")
        except OSError:
            return None

    def _live_opencode_pids(self) -> list[int]:
        live: list[int] = []
        proc_root = Path("/proc")
        for entry in proc_root.iterdir():
            if not entry.name.isdigit():
                continue
            cmdline_path = entry / "cmdline"
            try:
                raw = cmdline_path.read_bytes()
            except (FileNotFoundError, PermissionError, ProcessLookupError):
                continue
            if not raw:
                continue
            argv = [chunk.decode("utf-8", errors="ignore") for chunk in raw.split(b"\0") if chunk]
            if not argv:
                continue
            executable = os.path.basename(argv[0])
            if executable != "opencode":
                continue
            if len(argv) > 1 and argv[1] in IGNORED_SUBCOMMANDS:
                continue
            live.append(int(entry.name))
        return live

    def _sync_pidfds(self) -> None:
        desired = set(self._live_opencode_pids())
        current = set(self.pidfds)
        for pid in current - desired:
            fd = self.pidfds.pop(pid)
            self.selector.unregister(fd)
            os.close(fd)
        if not hasattr(os, "pidfd_open"):
            return
        for pid in desired - current:
            try:
                fd = os.pidfd_open(pid)
            except OSError:
                continue
            self.pidfds[pid] = fd
            self.selector.register(fd, selectors.EVENT_READ, ("pid", pid))

    def _drain_wake(self) -> None:
        while True:
            try:
                if not os.read(self.wake_r, 4096):
                    return
            except BlockingIOError:
                return

    def refresh(self, *, force: bool = False) -> None:
        self.server_config = self._load_server_config()
        self._sync_pidfds()
        self.state_manager.write(self.snapshot(), force=force)

    def run(self) -> None:
        self.api_watcher.start()
        watcher = InotifyWatcher(self.db_dir)
        self.selector.register(watcher.fileno(), selectors.EVENT_READ, ("db", watcher))
        self.selector.register(self.wake_r, selectors.EVENT_READ, ("wake", None))
        self.refresh(force=True)
        last_refresh = time.monotonic()
        pending = False

        try:
            while True:
                if pending:
                    timeout = max(0.0, REFRESH_MIN_INTERVAL - (time.monotonic() - last_refresh))
                else:
                    timeout = PROCESS_DISCOVERY_INTERVAL
                frame_delay = self.state_manager.next_frame_delay()
                if frame_delay is not None:
                    timeout = min(timeout, frame_delay)
                events = self.selector.select(timeout=timeout)
                self.state_manager.tick()
                if not events and not pending:
                    pending = True
                for key, _mask in events:
                    data = key.data
                    kind = data[0]
                    if kind == "db":
                        pending = data[1].drain() or pending
                    elif kind == "wake":
                        self._drain_wake()
                        pending = True
                    elif kind == "pid":
                        pending = True
                if pending and time.monotonic() - last_refresh >= REFRESH_MIN_INTERVAL:
                    self.refresh()
                    last_refresh = time.monotonic()
                    pending = False
        finally:
            self.api_watcher.stop()
            watcher.close()
            self.selector.close()
            os.close(self.wake_r)
            os.close(self.wake_w)
