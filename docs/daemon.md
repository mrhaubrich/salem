# Optional local daemon

Salem runs without a daemon by default. A daemon is an optional coordinator
for a working directory. It uses the same workspace journal and SQLite snapshot
as the embedded runtime. The journal remains authoritative, and existing
workspace locks coordinate writes from both modes.

## Start and inspect

Run these commands from the project directory used by the CLI or MCP server.
The daemon identity is based on the canonical current directory. Starting it
from a different directory creates a separate instance.

```sh
salem daemon status
salem daemon start
salem status
salem daemon doctor
salem daemon logs
salem daemon restart
salem daemon stop
```

`start` launches a background process. `foreground` runs the coordinator in
the current terminal and is suitable for a user service manager. Stop it from
another terminal with `salem daemon stop` in the same directory. Stop waits
for the coordinator lock to be released. A restart stops the old instance
before starting another. Existing leases and committed journal events remain
in the workspace.

`status` reports availability and compatibility, and includes the PID, version,
protocol and uptime when the instance responds. `doctor` reports the
available status, protocol and storage/transport types. `logs` reads up to
1 MiB of the background process's stderr log. Treat the log as local diagnostic
data and inspect it before sharing. Foreground output goes to its terminal or
service manager.

## Runtime selection

Set `SALEM_RUNTIME_MODE` in the environment of the CLI or MCP server.

| Value | Behavior |
| --- | --- |
| `auto` | Use a reachable daemon for routed operations. If the endpoint cannot be connected to, execute locally. Never starts a daemon. |
| `embedded` (default) | Execute locally without probing the daemon. |
| `daemon` | Require a reachable daemon for routed operations. Fail if it is unavailable. |

After connecting, the client checks the protocol, binary version and a
fingerprint of selected environment settings. In auto mode, a successful
handshake that reports incompatibility falls back to embedded execution.
Explicit daemon mode fails on incompatibility. A transport failure during the
handshake or after dispatch does not trigger a retry. A lost response can leave
a mutation's outcome unknown. Inspect status and history before deciding
whether to retry.

Routed operations include status, health, audit, changes, roadmap, plan,
next, claim, checkpoint, progress, block and unblock. Git assignments and
other operations requiring local host authority execute in the caller in auto
mode. Explicit daemon mode rejects operations requiring embedded execution.
MCP cancellation is checked while waiting for locks. Journal publication
requires a commit acknowledgement from the client. A response lost after
acknowledgement can leave the outcome unknown. Direct CLI and MCP handlers
such as advice can also execute locally.

The default runtime directory is `~/.local/state/salem/daemon`. Set
`SALEM_DAEMON_HOME` to an absolute directory to override it. The client and
daemon must use the same value. A per-directory subfolder contains the endpoint,
lock and background log. Do not share the endpoint file or copy it between
users or machines.

## Login startup

```sh
salem daemon enable
salem daemon disable
```

These commands explicitly register or remove startup for the current user
and project directory. Linux uses a systemd user unit under
`$XDG_CONFIG_HOME/systemd/user` or `~/.config/systemd/user`. macOS uses a
LaunchAgent under `~/Library/LaunchAgents`. Windows uses a per-user scheduled
logon task. The service manager must be available and permitted to manage user
services. Linux enables the unit for future startup, macOS bootstraps the
agent during enable, and Windows registers the logon task. Use `start` and
`stop` to control the current instance explicitly.

Registrations record the executable and working directory. If either moves,
disable the old registration before recreating it. Login services inherit
their service manager's environment. Configure any required environment
variables there as well. If registration fails partway through, inspect the
service manager and generated registration before retrying.

## Uninstall

From each project directory that enabled a daemon, run
`salem daemon uninstall`. This stops the instance, removes its user startup
registration and retires the owned endpoint while retaining the workspace,
locks and diagnostic logs. Repeat for every registered project.

After stopping all other Salem CLI and MCP writers, run the installer with
`--uninstall --confirm-stopped` on Unix or `-Uninstall -ConfirmStopped`
on Windows. The installer also uninstalls the current directory's daemon and
refuses to remove the executable if another registration still references it.
Backups, project data, agent configuration and customized skills are retained.
Remove agent integrations separately using the existing client removal commands
if desired.

## Budgets and configuration

The project may set a qualitative ceiling in `.salem/runtime.json`, for example

```json
{"budget":"guided"}
```

The file is limited to 4096 bytes. Valid values are `strict`, `guided` and
`flexible`. The most restrictive limit supplied by the project,
`SALEM_MODEL_BUDGET`, a request's `budget`, or
`runtime.budget_limits` wins. The latter accepts `host`, `project`,
`session` and `task` scopes. See [model budgets and recipes](../GUIDE.md#model-budgets-and-recipes)
for model catalog and authorization requirements.

Budgets guide advice and never authorize a model invocation or spending.
Keep local trust profiles and model grants out of imported plans. Runtime
environment variables belong to the process that evaluates the operation.
Daemon requests check that `SALEM_MODEL_BUDGET`, `SALEM_TRUST`, `HOME`,
`USERPROFILE`, `LOCALAPPDATA`, `XDG_CONFIG_HOME` and `PATH` match the
daemon's values. Restart the daemon after changing these settings, or use
embedded mode. Other environment variables are not included in that check.
Embedded mode uses the caller's environment.

## Security and limits

Unix uses a private domain socket with peer UID verification on both ends.
Windows uses local named pipes with a current-user SID access list and
peer SID verification on both ends. Remote pipe clients are rejected.
The endpoint file is checked for private ownership and permissions on Unix. The token is
the access credential, so processes running as the same user may be able to
use it. There is no encryption. Processes running as the same OS user can access the
endpoint.
Windows filesystem permissions depend on the user directory's ACLs. Use
trusted local workspaces and keep runtime files private.
The server restricts requests to an explicit operation allowlist. Commands
that run trusted checks or use Git assignment authority remain local.
Protect the endpoint from other users and keep runtime files private.

Frames are limited to 8 MiB and the daemon accepts up to eight active
connections. Busy connections can be rejected. The daemon does not provide
remote access, distributed synchronization, a separate database authority or
model execution. It does not authenticate reviewers. Back up matching sources
and journals before upgrades or moving a project. Keep all advising clients
on compatible versions and use embedded mode when a separate process
environment is unsuitable.

## Update handoff

Updates remain opt-in. Stage a locally supplied release through the Update
Manager using trusted release metadata. From the project directory, request
`salem daemon prepare-update activate`. Save the returned receipt and version.
For rollback use `salem daemon prepare-update rollback VERSION` with the
version of the installed backup. Preparation refuses active reservations and
blocks workspace mutations, including embedded writers.

Stop the daemon with `salem daemon stop`. Run the matching release installer
with its stopped-writers option and set `SALEM_UPDATE_WORKSPACE` to the
absolute canonical project directory and `SALEM_UPDATE_RECEIPT` to the receipt.
The activation archive must match the staged manifest. The installer verifies
the installed executable and its embedded status before removing the handoff.
Use `salem daemon start` to restart explicitly after a successful install.
Native startup registrations must be disabled before replacing their executable.

If installation fails, the marker remains in place. Inspect the installed
binary and installer recovery state before retrying. After confirming the
installer has stopped, an abandoned handoff can be cancelled with
`salem update-handoff cancel WORKSPACE RECEIPT`. If the daemon is still
running, `salem daemon resume RECEIPT` cancels the handoff. Cancellation does
not repair a failed installation. Keep the previous binary and project backup.
A failed activation can be recovered with the installer rollback option and
the same receipt when the backup matches the previous version. The receipt
coordinates local processes and is not a security boundary
against the same OS user.

## Local benchmark

Run `python3 tests/daemon_benchmark.py` after a debug build. The benchmark
reports repeated equivalent workloads, startup and shutdown timings, and
available OS resource counters. Results depend on the host and build mode.
Run it on each supported platform before setting production targets.
