#!/usr/bin/env python3

from __future__ import annotations

import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock
from pathlib import Path


PROJECT_ROOT = Path(__file__).resolve().parents[1]
SRC_DIR = PROJECT_ROOT / "src"
sys.path.insert(0, str(SRC_DIR))

from agent_icon import AgentIcon, resolve_agent_state  # noqa: E402
from config import AgentConfig, BarConfig, TrafficLightConfig, parse_config  # noqa: E402
from opencode_monitor import ApiEventWatcher, OpenCodeMonitor, ServerConfig  # noqa: E402
from state_manager import GREEN, HIDDEN, RED, YELLOW, IndicatorState, StateManager  # noqa: E402


class WaybarPayloadTests(unittest.TestCase):
    def test_indicator_payload_never_uses_empty_text(self) -> None:
        from state_manager import YELLOW  # noqa: PLC0415

        for state in (GREEN, YELLOW, RED):
            payload = state.payload()
            self.assertTrue(payload["text"].strip(), f"empty text for {state.color}")

    def test_waybar_module_default_output_has_visible_placeholder(self) -> None:
        with tempfile.TemporaryDirectory() as home_dir:
            env = {**os.environ, "HOME": home_dir}
            result = subprocess.run(
                ["python3", str(SRC_DIR / "waybar_module.py")],
                capture_output=True,
                text=True,
                check=True,
                env=env,
            )
        payload = json.loads(result.stdout)
        self.assertTrue(payload["text"].strip())
        self.assertEqual(payload["class"], "hidden")

    def test_waybar_module_repairs_legacy_empty_text_state(self) -> None:
        with tempfile.TemporaryDirectory() as home_dir:
            state_dir = Path(home_dir) / ".local/state/pixel-traffic-light"
            state_dir.mkdir(parents=True)
            (state_dir / "state.json").write_text(
                json.dumps({"text": "", "alt": "working", "class": "red", "tooltip": "OpenCode is working"}),
                encoding="utf-8",
            )
            env = {**os.environ, "HOME": home_dir}
            result = subprocess.run(
                ["python3", str(SRC_DIR / "waybar_module.py")],
                capture_output=True,
                text=True,
                check=True,
                env=env,
            )
        payload = json.loads(result.stdout)
        self.assertTrue(payload["text"].strip())
        self.assertEqual(payload["class"], "red")


class SegmentStateTests(unittest.TestCase):
    def test_single_color_maps_to_agent_state(self) -> None:
        self.assertEqual(resolve_agent_state(("green",)), "idle")
        self.assertEqual(resolve_agent_state(("yellow",)), "waiting")
        self.assertEqual(resolve_agent_state(("red",)), "working")

    def test_agent_state_priority(self) -> None:
        self.assertEqual(resolve_agent_state(("red", "yellow")), "waiting")
        self.assertEqual(resolve_agent_state(("idle", "red", "error")), "error")
        self.assertEqual(resolve_agent_state(("done", "idle")), "done")
        self.assertEqual(resolve_agent_state(("error", "yellow")), "error")
        self.assertEqual(resolve_agent_state(("done",)), "done")
        self.assertEqual(resolve_agent_state(("red",), {"red": "thinking"}), "thinking")
        self.assertEqual(resolve_agent_state(("done", "coffee")), "coffee")

    def test_state_keeps_all_segment_colors(self) -> None:
        state = IndicatorState.from_colors(("red", "green"))
        self.assertEqual(state.colors, ("red", "green"))
        self.assertEqual(state.color, "red")
        self.assertIn("2 OpenCode instances", state.tooltip)

    def test_empty_state_is_hidden(self) -> None:
        self.assertIs(IndicatorState.from_colors(()), HIDDEN)
        self.assertEqual(HIDDEN.payload()["class"], "hidden")

    def test_icon_frames_exist_for_every_state(self) -> None:
        frames_dir = PROJECT_ROOT / "assets" / "agent" / "frames"
        animated_dir = PROJECT_ROOT / "assets" / "agent" / "animated"
        states = (
            "working", "idle", "waiting", "done", "error",
            "thinking", "reading", "writing", "using-tool", "running-commands",
            "testing", "walking", "greeting", "coffee", "dance", "buffering",
            "deploy", "sleeping",
        )
        for state in states:
            self.assertTrue((animated_dir / f"{state}.svg").is_file())
            for frame in range(4):
                path = frames_dir / f"{state}-{frame}.svg"
                self.assertTrue(path.is_file(), f"missing frames/{state}-{frame}.svg")
                self.assertIn('shape-rendering="crispEdges"', path.read_text(encoding="utf-8"))
        self.assertEqual(len(list(frames_dir.glob("*-0.svg"))), len(states))


class ModeConfigTests(unittest.TestCase):
    def test_defaults_match_modes_guide(self) -> None:
        config = parse_config({})
        self.assertTrue(config.traffic_light.enabled)
        self.assertFalse(config.agent.enabled)
        self.assertEqual(config.agent.frame_ms, 400)

    def test_all_four_combinations_parse(self) -> None:
        for traffic in (True, False):
            for agent in (True, False):
                config = parse_config(
                    {
                        "traffic_light": {"enabled": traffic},
                        "agent": {"enabled": agent},
                    }
                )
                self.assertEqual(config.traffic_light.enabled, traffic)
                self.assertEqual(config.agent.enabled, agent)

    def test_config_reads_state_map(self) -> None:
        config = parse_config({"agent": {"state_map": {"red": "writing", "green": "sleeping"}}})
        self.assertEqual(config.agent.state_map, {"red": "writing", "green": "sleeping"})

    def test_config_clamps_agent_values(self) -> None:
        config = parse_config({"agent": {"size": 30, "frame_ms": 50}})
        self.assertEqual(config.agent.size, 32)
        self.assertEqual(config.agent.frame_ms, 100)

    def test_manager_writes_independent_outputs(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            state_file = Path(temp_dir) / "state.json"
            config = BarConfig(
                TrafficLightConfig(enabled=True, icon_dir="assets/traffic", size=32),
                AgentConfig(enabled=True, icon_dir="assets/agent", size=32, frame_ms=400, follow="main"),
            )
            manager = StateManager(state_file, config)
            manager.write(RED)
            traffic = json.loads(state_file.read_text(encoding="utf-8"))
            agent = json.loads((Path(temp_dir) / "agent.json").read_text(encoding="utf-8"))
            self.assertEqual(traffic["class"], "red")
            self.assertEqual(agent["class"], "greeting-0")
            self.assertTrue((Path(temp_dir) / "indicator.svg").is_file())

    def test_disabled_features_write_hidden_payloads(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            state_file = Path(temp_dir) / "state.json"
            config = BarConfig(
                TrafficLightConfig(enabled=False),
                AgentConfig(enabled=False),
            )
            manager = StateManager(state_file, config)
            manager.write(RED)
            traffic = json.loads(state_file.read_text(encoding="utf-8"))
            agent = json.loads((Path(temp_dir) / "agent.json").read_text(encoding="utf-8"))
            self.assertEqual(traffic["class"], "hidden")
            self.assertEqual(agent["class"], "hidden")


class AgentStateMachineTests(unittest.TestCase):
    class FixedRng:
        def __init__(self, roll: float = 0.1) -> None:
            self.roll = roll

        def uniform(self, low: float, high: float) -> float:
            return low

        def random(self) -> float:
            return self.roll

    def make_icon(self, temp_dir: str, roll: float = 0.1) -> AgentIcon:
        icon = AgentIcon(
            Path(temp_dir) / "agent.json",
            enabled=True,
            state_map={},
        )
        icon._rng = self.FixedRng(roll)
        return icon

    def test_session_start_greets_then_works(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            icon = self.make_icon(temp_dir)
            with mock.patch("agent_icon.time.monotonic", return_value=100.0):
                icon.set_state(RED)
            self.assertEqual(icon.agent_state, "greeting")
            with mock.patch("agent_icon.time.monotonic", return_value=102.0):
                icon.tick()
            self.assertEqual(icon.agent_state, "working")

    def test_generic_working_rotates_variants(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            icon = self.make_icon(temp_dir)
            with mock.patch("agent_icon.time.monotonic", return_value=100.0):
                icon.set_state(RED)
            with mock.patch("agent_icon.time.monotonic", return_value=102.0):
                icon.tick()
            with mock.patch("agent_icon.time.monotonic", return_value=107.0):
                icon.tick()
            self.assertEqual(icon.agent_state, "thinking")

    def test_idle_coffee_interlude_then_back_to_idle(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            icon = self.make_icon(temp_dir)
            with mock.patch("agent_icon.time.monotonic", return_value=100.0):
                icon.set_state(GREEN)
                icon._next_interlude_at = 101.0
            with mock.patch("agent_icon.time.monotonic", return_value=102.0):
                icon.tick()
            self.assertEqual(icon.agent_state, "coffee")
            with mock.patch("agent_icon.time.monotonic", return_value=120.0):
                icon.tick()
            self.assertEqual(icon.agent_state, "idle")

    def test_idle_never_repeats_same_interlude(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            icon = self.make_icon(temp_dir, roll=0.81)
            with mock.patch("agent_icon.time.monotonic", return_value=100.0):
                icon.set_state(GREEN)
                icon._last_interlude = "coffee"
                icon._next_interlude_at = 101.0
            with mock.patch("agent_icon.time.monotonic", return_value=102.0):
                icon.tick()
            self.assertEqual(icon.agent_state, "dance")

    def test_idle_falls_asleep_and_wakes_with_greeting(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            icon = self.make_icon(temp_dir)
            with mock.patch("agent_icon.time.monotonic", return_value=100.0):
                icon.set_state(GREEN)
                icon._sleep_after = 10.0
            with mock.patch("agent_icon.time.monotonic", return_value=115.0):
                icon.tick()
            self.assertEqual(icon.agent_state, "sleeping")
            with mock.patch("agent_icon.time.monotonic", return_value=120.0):
                icon.set_state(RED)
            self.assertEqual(icon.agent_state, "greeting")

    def test_dance_may_follow_done_without_interrupting_it(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            icon = self.make_icon(temp_dir, roll=0.1)
            with mock.patch("agent_icon.time.monotonic", return_value=100.0):
                icon.set_state(GREEN)
                icon.set_state(IndicatorState.from_colors(("done",)))
            self.assertEqual(icon.agent_state, "done")
            with mock.patch("agent_icon.time.monotonic", return_value=105.0):
                icon.tick()
            self.assertEqual(icon.agent_state, "done")
            with mock.patch("agent_icon.time.monotonic", return_value=110.0):
                icon.set_state(GREEN)
            self.assertEqual(icon.agent_state, "dance")

    def test_events_ignore_idle_timers(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            icon = self.make_icon(temp_dir)
            with mock.patch("agent_icon.time.monotonic", return_value=100.0):
                icon.set_state(IndicatorState.from_colors(("error",)))
            with mock.patch("agent_icon.time.monotonic", return_value=5000.0):
                icon.tick()
            self.assertEqual(icon.agent_state, "error")


class PermissionEventTests(unittest.TestCase):
    def test_asked_and_replied_events_track_pending_sessions(self) -> None:
        watcher = ApiEventWatcher(ServerConfig("127.0.0.1", 4096), -1)
        asked = b'data: {"payload": {"id": "evt1", "type": "permission.asked", "properties": {"id": "per_1", "sessionID": "ses_1"}}}'
        replied = b'data: {"payload": {"id": "evt2", "type": "permission.replied", "properties": {"requestID": "per_1", "sessionID": "ses_1"}}}'
        watcher._track(asked)
        self.assertEqual(watcher.pending_sessions(), {"ses_1"})
        watcher._track(replied)
        self.assertEqual(watcher.pending_sessions(), set())

    def test_v2_permission_events_are_tracked(self) -> None:
        watcher = ApiEventWatcher(ServerConfig("127.0.0.1", 4096), -1)
        asked = b'data: {"payload": {"id": "evt1", "type": "permission.v2.asked", "properties": {"id": "per_2", "sessionID": "ses_2"}}}'
        replied = b'data: {"payload": {"id": "evt2", "type": "permission.v2.replied", "properties": {"requestID": "per_2", "sessionID": "ses_2"}}}'
        watcher._track(asked)
        self.assertEqual(watcher.pending_sessions(), {"ses_2"})
        watcher._track(replied)
        self.assertEqual(watcher.pending_sessions(), set())

    def test_reply_keeps_other_pending_permission_in_session(self) -> None:
        watcher = ApiEventWatcher(ServerConfig("127.0.0.1", 4096), -1)
        first = b'data: {"payload": {"type": "permission.asked", "properties": {"id": "per_1", "sessionID": "ses_1"}}}'
        second = b'data: {"payload": {"type": "permission.asked", "properties": {"id": "per_2", "sessionID": "ses_1"}}}'
        replied = b'data: {"payload": {"type": "permission.replied", "properties": {"requestID": "per_1", "sessionID": "ses_1"}}}'
        for line in (first, second, replied):
            watcher._track(line)
        self.assertEqual(watcher.pending_sessions(), {"ses_1"})


class FakeMonitor(OpenCodeMonitor):
    def __init__(self, db_path: Path, live_pids: list[int], cwds: dict[int, str] | None = None) -> None:
        self._test_live_pids = live_pids
        self._test_cwds = cwds or {}
        manager = StateManager(db_path.parent / "state.json")
        super().__init__(manager)
        self.db_path = db_path
        self.db_dir = db_path.parent

    def _server_status(self):
        return None

    def _proc_cwd(self, pid: int) -> str | None:
        return self._test_cwds.get(pid)

    def _live_opencode_pids(self) -> list[int]:
        return list(self._test_live_pids)


class MonitorFallbackTests(unittest.TestCase):
    def create_db(self, db_path: Path) -> None:
        connection = sqlite3.connect(db_path)
        connection.executescript(
            """
            create table session (
              id text primary key,
              directory text,
              parent_id text,
              time_archived integer,
              time_updated integer not null
            );
            create table message (
              id text primary key,
              session_id text not null,
              time_created integer not null,
              time_updated integer not null,
              data text not null
            );
            create table part (
              id text primary key,
              message_id text not null,
              session_id text not null,
              time_created integer not null,
              time_updated integer not null,
              data text not null
            );
            """
        )
        connection.commit()
        connection.close()

    def test_stale_old_running_session_does_not_force_red(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            db_path = Path(temp_dir) / "opencode.db"
            self.create_db(db_path)
            connection = sqlite3.connect(db_path)
            connection.executemany(
                "insert into session (id, directory, time_updated) values (?, ?, ?)",
                [("old-session", temp_dir, 100), ("current-session", temp_dir, 200)],
            )
            connection.execute(
                "insert into message (id, session_id, time_created, time_updated, data) values (?, ?, ?, ?, ?)",
                (
                    "msg-current",
                    "current-session",
                    200,
                    200,
                    json.dumps({"role": "assistant", "time": {"created": 200, "completed": 201}}),
                ),
            )
            connection.execute(
                "insert into part (id, message_id, session_id, time_created, time_updated, data) values (?, ?, ?, ?, ?, ?)",
                (
                    "part-old",
                    "msg-old",
                    "old-session",
                    100,
                    100,
                    json.dumps({"type": "tool", "tool": "bash", "state": {"status": "running"}}),
                ),
            )
            connection.commit()
            connection.close()

            monitor = FakeMonitor(db_path, [111])
            self.assertEqual(monitor.snapshot(), GREEN)

    def test_latest_live_session_running_tool_is_red(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            db_path = Path(temp_dir) / "opencode.db"
            self.create_db(db_path)
            connection = sqlite3.connect(db_path)
            connection.execute(
                "insert into session (id, directory, time_updated) values (?, ?, ?)",
                ("current-session", temp_dir, 200),
            )
            connection.execute(
                "insert into part (id, message_id, session_id, time_created, time_updated, data) values (?, ?, ?, ?, ?, ?)",
                (
                    "part-current",
                    "msg-current",
                    "current-session",
                    200,
                    200,
                    json.dumps({"type": "tool", "tool": "bash", "state": {"status": "running"}}),
                ),
            )
            connection.commit()
            connection.close()

            monitor = FakeMonitor(db_path, [111])
            self.assertEqual(monitor.snapshot().colors, ("running-commands",))

    def test_pending_permission_wins_over_running_tool(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            db_path = Path(temp_dir) / "opencode.db"
            self.create_db(db_path)
            connection = sqlite3.connect(db_path)
            connection.execute(
                "insert into session (id, directory, time_updated) values (?, ?, ?)",
                ("current-session", temp_dir, 200),
            )
            connection.execute(
                "insert into part (id, message_id, session_id, time_created, time_updated, data) values (?, ?, ?, ?, ?, ?)",
                (
                    "part-current",
                    "msg-current",
                    "current-session",
                    200,
                    200,
                    json.dumps({"type": "tool", "tool": "bash", "state": {"status": "running"}}),
                ),
            )
            connection.commit()
            connection.close()

            monitor = FakeMonitor(db_path, [111])
            monitor._server_status = lambda: {"current-session": "yellow"}
            self.assertEqual(monitor.snapshot(), YELLOW)

    def test_permission_ask_in_log_marks_session_yellow(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            db_path = Path(temp_dir) / "opencode.db"
            self.create_db(db_path)
            connection = sqlite3.connect(db_path)
            connection.execute(
                "insert into session (id, directory, time_updated) values (?, ?, ?)",
                ("ses_aaa", temp_dir, 200),
            )
            connection.execute(
                "insert into part (id, message_id, session_id, time_created, time_updated, data) values (?, ?, ?, ?, ?, ?)",
                (
                    "part-current",
                    "msg-current",
                    "ses_aaa",
                    200,
                    200,
                    json.dumps({"type": "tool", "tool": "bash", "state": {"status": "running"}}),
                ),
            )
            connection.commit()
            connection.close()

            log_path = Path(temp_dir) / "opencode.log"
            log_path.write_text(
                "timestamp=t run=abc123 message=loop session.id=ses_aaa step=4\n"
                'timestamp=t run=abc123 message=asking id=per_1 permission=external_directory patterns="[\\"/tmp/*\\"]"\n',
                encoding="utf-8",
            )

            monitor = FakeMonitor(db_path, [111])
            monitor.log_path = log_path
            monitor._log_inode = None
            self.assertEqual(monitor.snapshot(), YELLOW)

            # Parallel tools keep logging while the dialog is open — must stay yellow.
            with log_path.open("a", encoding="utf-8") as handle:
                handle.write("timestamp=t run=abc123 message=loop session.id=ses_aaa step=5\n")
                handle.write(
                    'timestamp=t run=abc123 message=evaluated permission=bash pattern="ls /home/alvi" '
                    "action.permission=* action.action=allow action.pattern=*\n"
                )
            self.assertEqual(monitor.snapshot(), YELLOW)

            # Explicit reply resolves the ask → falls back to DB (running tool = red).
            with log_path.open("a", encoding="utf-8") as handle:
                handle.write('timestamp=t run=abc123 message=replied requestID=per_1 reply="once"\n')
            self.assertEqual(monitor.snapshot().colors, ("running-commands",))

    def test_matching_evaluated_pattern_resolves_permission_ask(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            db_path = Path(temp_dir) / "opencode.db"
            self.create_db(db_path)
            connection = sqlite3.connect(db_path)
            connection.execute(
                "insert into session (id, directory, time_updated) values (?, ?, ?)",
                ("ses_aaa", temp_dir, 200),
            )
            connection.execute(
                "insert into part (id, message_id, session_id, time_created, time_updated, data) values (?, ?, ?, ?, ?, ?)",
                (
                    "part-current",
                    "msg-current",
                    "ses_aaa",
                    200,
                    200,
                    json.dumps({"type": "tool", "tool": "bash", "state": {"status": "running"}}),
                ),
            )
            connection.commit()
            connection.close()

            log_path = Path(temp_dir) / "opencode.log"
            log_path.write_text(
                "timestamp=t run=abc123 message=loop session.id=ses_aaa step=4\n"
                'timestamp=t run=abc123 message=asking id=per_1 permission=external_directory patterns="[\\"/etc/*\\"]"\n',
                encoding="utf-8",
            )

            monitor = FakeMonitor(db_path, [111])
            monitor.log_path = log_path
            monitor._log_inode = None
            self.assertEqual(monitor.snapshot(), YELLOW)

            # Tool proceeds after allow: evaluated pattern hits the asked path glob.
            with log_path.open("a", encoding="utf-8") as handle:
                handle.write(
                    'timestamp=t run=abc123 message=evaluated permission=bash pattern="cat /etc/os-release" '
                    "action.permission=* action.action=allow action.pattern=*\n"
                )
            self.assertEqual(monitor.snapshot().colors, ("running-commands",))

    def test_matching_evaluated_pattern_without_leading_slash_resolves_ask(self) -> None:
        self.assertTrue(
            OpenCodeMonitor._eval_resolves_permission(
                ["/usr/share/omarchy/default/agents/skills/omarchy/*"],
                "usr/share/omarchy/default/agents/skills/omarchy/capture.md",
            )
        )

    def test_stale_permission_ask_is_dropped_when_session_idle(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            db_path = Path(temp_dir) / "opencode.db"
            self.create_db(db_path)
            connection = sqlite3.connect(db_path)
            connection.execute(
                "insert into session (id, directory, time_updated) values (?, ?, ?)",
                ("ses_idle", temp_dir, 200),
            )
            connection.execute(
                "insert into message (id, session_id, time_created, time_updated, data) values (?, ?, ?, ?, ?)",
                (
                    "msg-done",
                    "ses_idle",
                    200,
                    200,
                    json.dumps({"role": "assistant", "time": {"created": 200, "completed": 201}}),
                ),
            )
            connection.commit()
            connection.close()

            log_path = Path(temp_dir) / "opencode.log"
            log_path.write_text(
                "timestamp=t run=abc123 message=loop session.id=ses_idle step=4\n"
                'timestamp=t run=abc123 message=asking id=per_stale permission=bash patterns="[\\"git status\\"]"\n',
                encoding="utf-8",
            )

            monitor = FakeMonitor(db_path, [111])
            monitor.log_path = log_path
            monitor._log_inode = None
            # Session has no active tool and assistant message is completed —
            # a reject leaves no matching evaluated line, so drop the ask.
            self.assertEqual(monitor.snapshot(), GREEN)
            self.assertNotIn("per_stale", monitor._pending_perms)

    def test_subagent_question_marks_parent_yellow(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            db_path = Path(temp_dir) / "opencode.db"
            self.create_db(db_path)
            connection = sqlite3.connect(db_path)
            connection.executemany(
                "insert into session (id, directory, parent_id, time_updated) values (?, ?, ?, ?)",
                [
                    ("parent-session", temp_dir, None, 200),
                    ("child-session", temp_dir, "parent-session", 201),
                ],
            )
            connection.execute(
                "insert into part (id, message_id, session_id, time_created, time_updated, data) values (?, ?, ?, ?, ?, ?)",
                (
                    "part-question",
                    "msg-question",
                    "child-session",
                    201,
                    201,
                    json.dumps({"type": "tool", "tool": "question", "state": {"status": "pending"}}),
                ),
            )
            connection.commit()
            connection.close()

            monitor = FakeMonitor(db_path, [111])
            self.assertEqual(monitor.snapshot(), YELLOW)

    def test_two_instances_split_into_two_colors(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            db_path = Path(temp_dir) / "opencode.db"
            self.create_db(db_path)
            connection = sqlite3.connect(db_path)
            connection.executemany(
                "insert into session (id, directory, time_updated) values (?, ?, ?)",
                [("busy-session", temp_dir, 200), ("idle-session", temp_dir, 100)],
            )
            connection.execute(
                "insert into part (id, message_id, session_id, time_created, time_updated, data) values (?, ?, ?, ?, ?, ?)",
                (
                    "part-busy",
                    "msg-busy",
                    "busy-session",
                    200,
                    200,
                    json.dumps({"type": "tool", "tool": "bash", "state": {"status": "running"}}),
                ),
            )
            connection.commit()
            connection.close()

            monitor = FakeMonitor(db_path, [111, 222])
            state = monitor.snapshot()
            self.assertEqual(state.colors, ("running-commands", "green"))

    def test_fresh_unmatched_dir_session_beats_stale_cwd_session(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            db_path = Path(temp_dir) / "opencode.db"
            self.create_db(db_path)
            now = int(time.time() * 1000)
            connection = sqlite3.connect(db_path)
            connection.executemany(
                "insert into session (id, directory, time_updated) values (?, ?, ?)",
                [
                    ("fresh-cwd", "/home/alvi", now - 1_000),
                    ("fresh-other", "/other", now - 2_000),
                    ("stale-cwd", "/home/alvi", now - 86_400_000),
                ],
            )
            connection.executemany(
                "insert into part (id, message_id, session_id, time_created, time_updated, data) values (?, ?, ?, ?, ?, ?)",
                [
                    ("part-1", "msg-1", "fresh-cwd", now - 1_000, now - 1_000, json.dumps({"type": "tool", "tool": "bash", "state": {"status": "running"}})),
                    ("part-2", "msg-2", "fresh-other", now - 2_000, now - 2_000, json.dumps({"type": "tool", "tool": "bash", "state": {"status": "running"}})),
                ],
            )
            connection.commit()
            connection.close()

            monitor = FakeMonitor(
                db_path,
                [111, 222],
                {111: "/home/alvi", 222: "/home/alvi"},
            )
            state = monitor.snapshot()
            self.assertEqual(state.colors, ("running-commands", "running-commands"))

    def _seed_assistant(self, temp_dir: str, *, completed: int | None, error: bool = False) -> Path:
        db_path = Path(temp_dir) / "opencode.db"
        self.create_db(db_path)
        connection = sqlite3.connect(db_path)
        connection.execute(
            "insert into session (id, directory, time_updated) values (?, ?, ?)",
            ("ses_mode", temp_dir, completed or 200),
        )
        data = {"role": "assistant", "time": {"created": completed or 200}}
        if completed is not None:
            data["time"]["completed"] = completed
        if error:
            data["error"] = {"name": "APIError", "data": {"message": "quota limit"}}
        connection.execute(
            "insert into message (id, session_id, time_created, time_updated, data) values (?, ?, ?, ?, ?)",
            ("msg-mode", "ses_mode", completed or 200, completed or 200, json.dumps(data)),
        )
        connection.commit()
        connection.close()
        return db_path

    def test_recently_completed_assistant_is_done(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            now_ms = int(time.time() * 1000)
            db_path = self._seed_assistant(temp_dir, completed=now_ms - 60_000)
            monitor = FakeMonitor(db_path, [111])
            self.assertEqual(monitor.snapshot().colors, ("done",))

    def test_done_transitions_to_idle_after_five_minutes(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            now_ms = int(time.time() * 1000)
            db_path = self._seed_assistant(temp_dir, completed=now_ms - 6 * 60_000)
            monitor = FakeMonitor(db_path, [111])
            self.assertEqual(monitor.snapshot(), GREEN)

    def test_first_open_with_no_assistant_reply_is_idle(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            db_path = Path(temp_dir) / "opencode.db"
            self.create_db(db_path)
            connection = sqlite3.connect(db_path)
            connection.execute(
                "insert into session (id, directory, time_updated) values (?, ?, ?)",
                ("ses_idle", temp_dir, int(time.time() * 1000)),
            )
            connection.execute(
                "insert into message (id, session_id, time_created, time_updated, data) values (?, ?, ?, ?, ?)",
                ("msg-user", "ses_idle", 200, 200, json.dumps({"role": "user", "time": {"created": 200}})),
            )
            connection.commit()
            connection.close()
            monitor = FakeMonitor(db_path, [111])
            self.assertEqual(monitor.snapshot(), GREEN)

    def test_assistant_error_shows_error_state(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            now_ms = int(time.time() * 1000)
            db_path = self._seed_assistant(temp_dir, completed=now_ms - 10_000, error=True)
            monitor = FakeMonitor(db_path, [111])
            self.assertEqual(monitor.snapshot().colors, ("error",))

    def test_running_tool_overrides_done_state(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            now_ms = int(time.time() * 1000)
            db_path = self._seed_assistant(temp_dir, completed=now_ms - 10_000)
            connection = sqlite3.connect(db_path)
            connection.execute(
                "insert into part (id, message_id, session_id, time_created, time_updated, data) values (?, ?, ?, ?, ?, ?)",
                (
                    "part-run",
                    "msg-mode",
                    "ses_mode",
                    now_ms,
                    now_ms,
                    json.dumps({"type": "tool", "tool": "bash", "state": {"status": "running"}}),
                ),
            )
            connection.commit()
            connection.close()
            monitor = FakeMonitor(db_path, [111])
            self.assertEqual(monitor.snapshot().colors, ("running-commands",))

    def _snapshot_with_tool(self, tool: str, command: str | None = None) -> tuple[str, ...]:
        with tempfile.TemporaryDirectory() as temp_dir:
            db_path = Path(temp_dir) / "opencode.db"
            self.create_db(db_path)
            connection = sqlite3.connect(db_path)
            connection.execute(
                "insert into session (id, directory, time_updated) values (?, ?, ?)",
                ("ses_tool", temp_dir, 200),
            )
            state: dict[str, object] = {"status": "running"}
            if command is not None:
                state["input"] = {"command": command}
            connection.execute(
                "insert into part (id, message_id, session_id, time_created, time_updated, data) values (?, ?, ?, ?, ?, ?)",
                (
                    "part-tool",
                    "msg-tool",
                    "ses_tool",
                    200,
                    200,
                    json.dumps({"type": "tool", "tool": tool, "state": state}),
                ),
            )
            connection.commit()
            connection.close()
            return FakeMonitor(db_path, [111]).snapshot().colors

    def test_tool_activities_are_detected(self) -> None:
        self.assertEqual(self._snapshot_with_tool("read"), ("reading",))
        self.assertEqual(self._snapshot_with_tool("grep"), ("reading",))
        self.assertEqual(self._snapshot_with_tool("edit"), ("writing",))
        self.assertEqual(self._snapshot_with_tool("write"), ("writing",))
        self.assertEqual(self._snapshot_with_tool("task"), ("using-tool",))
        self.assertEqual(self._snapshot_with_tool("bash", "ls -la"), ("running-commands",))
        self.assertEqual(self._snapshot_with_tool("bash", "pytest -q"), ("testing",))
        self.assertEqual(self._snapshot_with_tool("bash", "git push origin main"), ("deploy",))
        self.assertEqual(self._snapshot_with_tool("bash", "pacman -S vim"), ("buffering",))
        self.assertEqual(self._snapshot_with_tool("bash", "git clone https://x/y"), ("walking",))
        self.assertEqual(self._snapshot_with_tool("webfetch"), ("walking",))

    def test_generating_without_tool_is_thinking(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            db_path = Path(temp_dir) / "opencode.db"
            self.create_db(db_path)
            connection = sqlite3.connect(db_path)
            connection.execute(
                "insert into session (id, directory, time_updated) values (?, ?, ?)",
                ("ses_think", temp_dir, 200),
            )
            connection.execute(
                "insert into message (id, session_id, time_created, time_updated, data) values (?, ?, ?, ?, ?)",
                (
                    "msg-think",
                    "ses_think",
                    200,
                    200,
                    json.dumps({"role": "assistant", "time": {"created": 200}}),
                ),
            )
            connection.commit()
            connection.close()
            monitor = FakeMonitor(db_path, [111])
            self.assertEqual(monitor.snapshot().colors, ("thinking",))

    def test_server_busy_is_thinking_and_retry_is_waiting_or_coffee(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            monitor = FakeMonitor(Path(temp_dir) / "opencode.db", [])
            responses = [
                {"ok": True},
                {"ses_a": {"type": "busy"}, "ses_b": {"type": "retry"}, "ses_c": {"type": "retry", "action": "retry"}},
                [],
                [],
            ]
            monitor._request_json = lambda *args, **kwargs: responses.pop(0)
            status = OpenCodeMonitor._server_status(monitor)
            self.assertEqual(status, {"ses_a": "thinking", "ses_b": "coffee", "ses_c": "waiting"})

    def test_no_live_opencode_process_hides_indicator(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            db_path = Path(temp_dir) / "opencode.db"
            self.create_db(db_path)
            monitor = FakeMonitor(db_path, [])
            self.assertEqual(monitor.snapshot(), HIDDEN)


if __name__ == "__main__":
    unittest.main()
