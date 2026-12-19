"""Disposable profile lifecycles. Never pass real host settings or credentials."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib

salem = Path(__file__).resolve().parents[1] / 'target/debug/salem'


def invoke(*argv, data='', fail=False):
    p = subprocess.run(argv, cwd=project, env=env, input=data, text=True,
                       capture_output=True, timeout=20)
    assert (p.returncode != 0) == fail, (argv, p.stderr)
    return p.stdout


def call(name, **args):
    # Each request starts a fresh process using the installed command.
    request = dict(jsonrpc='2.0', id=1, method='tools/call',
                   params=dict(name=name, arguments=args))
    result = json.loads(invoke(*command, data=json.dumps(request)+'\n'))['result']
    assert not result['isError'], result
    return json.loads(result['content'][0]['text'])


for host, binary, section in [('codex', 'codex', 'mcp_servers'),
                              ('claude', 'claude', 'mcpServers'),
                              ('copilot', 'copilot', 'mcpServers'),
                              ('vscode', 'code', 'servers'),
                              ('opencode', 'opencode', 'mcp')]:
    with tempfile.TemporaryDirectory() as tmp:
        home = Path(tmp).resolve()
        profile = home / ('.'+host)
        project = home / 'project'
        profile.mkdir()
        project.mkdir()
        env = dict(HOME=str(home), CODEX_HOME=str(home/'.codex'),
                   XDG_CONFIG_HOME=str(home/'.config'), PATH=os.environ['PATH'])
        config = profile / ('config.toml' if host == 'codex' else 'settings.json')
        client = [salem, 'client', host]
        if host == 'codex':
            original = b'# retain comment\nmodel = "fixture"\n'
            parse = tomllib.loads
        else:
            ambiguous = b'{"settings":{"key":1,"key":2}}'
            config.write_bytes(ambiguous)
            invoke(*client, 'install', config, fail=True)
            assert config.read_bytes() == ambiguous
            original = b'{"settings":{"nested":[null,true,42]}}\n'
            parse = json.loads
        config.write_bytes(original)
        invoke(*client, 'preview', config)
        assert config.read_bytes() == original
        invoke(*client, 'install', config)
        skills = profile / 'skills'
        assert json.loads(invoke(salem, 'install-skill', skills))['action'] == 'installed'
        assert json.loads(invoke(salem, 'install-skill', skills))['action'] == 'unchanged'
        installed = config.read_bytes()
        parsed = parse(installed.decode())
        entry = parsed.pop(section)['salem']
        assert parsed == parse(original.decode())
        host_exe = shutil.which(binary)
        discovery = 'unavailable' if not host_exe else 'present, discovery untested'
        if host == 'codex' and host_exe:
            version = invoke(host_exe, '--version').strip()
            server = json.loads(invoke(host_exe, 'mcp', 'get', 'salem', '--json'))
            assert server['enabled'] and server['transport']['type'] == 'stdio'
            entry = server['transport']
            discovery = version + ' native discovery and removal'
        command = entry['command'] if host == 'opencode' else [entry['command'], *entry['args']]
        assert command == [str(salem), 'mcp']
        task = dict(id='A', phase='test', objective='Resume', steps=['one', 'two'],
                    acceptance='pass', requires=[], importance=1, difficulty=1)
        call('plan', revision=0, tasks=[task])
        assert call('next', revision=1)['active']['id'] == 'A'
        call('checkpoint', revision=2, step=1, note='saved')
        shutil.rmtree(project/'.salem/cache', ignore_errors=True)
        resumed = call('next', revision=3)
        assert resumed['revision'] == 3 and resumed['active']['step'] == 1
        config.write_bytes(installed+b' ')
        invoke(*client, 'remove', config, fail=True)
        assert config.read_bytes() == installed+b' '
        config.write_bytes(installed)
        assert json.loads(invoke(salem, 'remove-skill', skills))['action'] == 'removed'
        assert not (skills/'salem/SKILL.md').exists()
        invoke(*client, 'remove', config)
        assert config.read_bytes() == original
        if host == 'codex' and host_exe:
            servers = json.loads(invoke(host_exe, 'mcp', 'list', '--json'))
            assert all(item['name'] != 'salem' for item in servers)
        print(host, discovery, 'profile install, direct MCP resume and restoration passed')
