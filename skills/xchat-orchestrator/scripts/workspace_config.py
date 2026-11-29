#!/usr/bin/env python3
"""Resolve the sole Neo Projects root; Harness assets follow the installed CLI."""
from __future__ import annotations
import json
import os
import subprocess
import shutil
from pathlib import Path


def load_workspace_config() -> dict[str, object]:
    # The installed native config manager owns TOML interpretation. Do not
    # parse TOML independently or fall back to stale JSON after migration.
    neo_home = Path(os.environ.get('NEO_HOME', Path.home() / '.neo'))
    if not neo_home.is_absolute():
        raise ValueError('NEO_HOME must be an absolute path')
    marker = neo_home / "layout-v1"
    try:
        marker.lstat()
        if marker.is_symlink() or not marker.is_file() or marker.stat().st_size != 2 or marker.read_bytes() != b"1\n":
            raise ValueError("Invalid Neo layout marker")
        migrated = True
    except FileNotFoundError:
        migrated = False
        try:
            (neo_home / "state/layout-migration.json").lstat()
        except FileNotFoundError:
            pass
        else:
            raise ValueError("Neo path migration is pending")
    try:
        (neo_home / 'config.toml').lstat()
        canonical_present = True
    except FileNotFoundError:
        canonical_present = False
    if canonical_present:
        harness = Path(__file__).resolve().parents[3]
        bundled = harness / 'bin/neo'
        executable = str(bundled) if bundled.is_file() else shutil.which('neo')
        if not executable:
            raise ValueError('Shared Neo config manager unavailable')
        try:
            result = subprocess.run([executable, 'config', 'workspace'], check=True,
                                    capture_output=True, text=True, timeout=30)
            config = json.loads(result.stdout)
        except (OSError, subprocess.SubprocessError, json.JSONDecodeError) as exc:
            raise ValueError('Shared Neo config manager could not read workspace') from exc
    else:
        path = Path(os.environ.get('NEO_WORKSPACE_CONFIG', neo_home / 'data/service-config/workspace.json' if migrated else Path.home() / '.config/neo/workspace.json')).expanduser()
        try:
            config = json.loads(path.read_text(encoding='utf-8'))
        except FileNotFoundError:
            config = {'schemaVersion': 1, 'neoRoot': str(Path.home() / 'Workspace')}
        except (OSError, json.JSONDecodeError) as exc:
            raise ValueError(f'Cannot read Neo configuration: {exc}') from exc
    if not isinstance(config, dict) or set(config) != {'schemaVersion', 'neoRoot'} or type(config.get('schemaVersion')) is not int or config.get('schemaVersion') != 1:
        raise ValueError('Invalid Neo workspace configuration')
    value = os.environ['NEO_ROOT'] if 'NEO_ROOT' in os.environ else config['neoRoot']
    if not isinstance(value, str) or not Path(value).is_absolute():
        raise ValueError('NEO_ROOT must be an absolute path')
    root = Path(value).resolve()
    if not root.is_dir():
        raise ValueError(f'NEO_ROOT is not an accessible directory: {root}')
    harness = Path(__file__).resolve().parents[3]
    return {'schemaVersion': 1, 'neoRoot': root, 'harnessRoot': harness}
