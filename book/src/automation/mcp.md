# MCP

`localraster-automation` implements an MCP server over stdio with two backends:

- **Headless:** an in-process `Headless` session owns the engine and performs file I/O.
- **Bridge:** `BridgeClient` forwards tools to a desktop application started with `localraster --control <port>`.

For a source checkout, first [install the CLI on PATH and register the server](../../../docs/mcp.md#install-and-register).
The installed binary survives `cargo clean`; a symlink into `target/release` does not.

Start the headless server with:

```sh
localraster-cli mcp --automation-read-root /work/project --automation-write-root /work/project
```

Bridge to a running desktop application with the same private token file used by the app:

```sh
localraster-cli mcp --bridge 127.0.0.1:7878 --control-token-file /private/path/control.token
```

A desktop application started without a token generates one, keeps it in a private per-port file
and prints only that file's path (`localraster: control token file: <path>`); that path is the one to
pass to `--control-token-file`. The bridge never looks for a token on its own. The path is fixed, so
it can be found without seeing that output (a release app on Windows started from the Start menu has
no console):

- Windows: `%USERPROFILE%\.localraster\control-<port>.token`
- Unix: `$XDG_RUNTIME_DIR/localraster/control-<port>.token`, or `~/.cache/localraster/control-<port>.token`
  without `XDG_RUNTIME_DIR`

`--connect` is the same flag as `--bridge` (the suite's name): a bare port means `127.0.0.1`, and a
host that isn't loopback is refused before the bridge connects. The bridge also checks the resolved
addresses: one that isn't loopback (a `localhost` the hosts file sends elsewhere) is skipped before
connecting, so the token never leaves the machine.

Use absolute root paths in MCP client configurations, since a relative root is resolved from the
client's launch directory. In bridge mode the roots are configured on the desktop app, and root
flags on `localraster-cli mcp --bridge` are rejected. Explicit `--control-token` and
`--control-token-file` flags require `--bridge` (or `LOCALRASTER_CONTROL_PORT`) and are mutually
exclusive; bridge credentials can also come from `LOCALRASTER_CONTROL_TOKEN` or
`LOCALRASTER_CONTROL_TOKEN_FILE`. Each launch option
except `--help`/`-h` takes one non-empty value and cannot be repeated. Stray positional arguments,
missing values and options for the wrong mode are usage errors (exit 2) reported on stderr before
the server starts.

Tools cover session/document operations, command discovery and execution, batching, and—when bridged—UI inspection and control. Tool schemas improve correctness but are not authorization boundaries.

## From an installed release

The release packages ship `localraster-cli` alongside the desktop app, so no build is needed:

| Install | CLI |
|---|---|
| Windows (MSI) | `C:\Program Files\Local Raster\localraster-cli.exe` (per-machine install, or wherever you installed it), not on `PATH` |
| Linux (deb, rpm) | `/usr/bin/localraster-cli` |
| Linux (tarball) | `localraster-cli-<version>-linux-x86_64.tar.gz`, a separate release asset |

```sh
# Windows (PowerShell), default install folder
claude mcp add localraster -- "C:\Program Files\Local Raster\localraster-cli.exe" mcp --automation-read-root <dir> --automation-write-root <dir>
# Linux, or the CLI tarball unpacked onto PATH
claude mcp add localraster -- localraster-cli mcp --automation-read-root <dir> --automation-write-root <dir>
```

## Security notes

Stdio MCP does not open a network listener. Its client receives only the read and write roots
explicitly granted at launch; omitting a root omits that authority. Bridge mode authenticates its
loopback control connection with a bearer token before invoking any control method and uses the
roots configured on the desktop process.

The current server does not issue scoped sessions or distinguish trusted tools from high-impact tools. Authentication proves possession of the token; it does not restrict an authenticated client to document-only access. Do not expose either transport through an untrusted broker, shell, proxy, or remote service without adding an external policy boundary.

Filesystem capabilities are implemented. General tool and method capabilities remain
[proposed](../security/automation-security.md).

The five shared core tools are `command_list`, `command_run`, `command_batch`, `doc_inspect`
and `render_preview`. Existing documented tools, including `doc_render_preview`, remain
listed. `localraster://document` and `localraster://commands` expose live JSON. Direct headless
Render Video supports progress and cancellation using the granted write root; see
[`docs/mcp.md`](../../../docs/mcp.md) for arguments, cleanup and transport behavior.
