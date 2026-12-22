# 15 Deployment

This chapter describes **one way** of deploying a service: a container image built on a workstation
from a committed tree, shipped over SSH to a Linux host you run, and started with Docker Compose,
with HTTPS terminated by one proxy per host. It has run several production services and works well.
It is not a requirement. A project on a platform (a PaaS, Kubernetes, serverless) skips the
commands and keeps the principles, which are the parts most rules here exist to protect:

- an image is exactly the commit it is labelled with;
- configuration is validated before the running service is touched;
- a release watches what it started and undoes itself if it does not stay up;
- the deploy script's failure paths are rehearsed before they are needed;
- the process runs with the least privilege it needs.

## Releases

### DE-1 (SHOULD) Build the image from the committed tree, and tag it with the commit.
`git archive HEAD | docker build -`, tagged `<service>:<12-character commit>`, with the commit
passed as a build argument so the running service can report its revision. Ship it with `docker
save | gzip | ssh <host> docker load`, or push it to a registry and deploy by digest. A release
refuses uncommitted changes. Building on the server is acceptable where the image is very large and
the server's layer cache makes a rebuild cheap; it still builds only a committed revision.

**Why:** an image built from the working tree can contain what no commit does, and the server needs
only Docker.

**Enforced by:** Engineer — the release script refuses a dirty tree; `git archive` cannot see an
uncommitted file.

### DE-2 (SHOULD) Each service lives in one directory on the host, with its compose file and its environment file.
`/opt/<service>/compose.yaml` (installed by the release from the repository's production compose
file) and `/opt/<service>/.env` (the operator's, mode 600, DP-2). The release records the image tag
in the `.env` and edits only the lines it owns.

**Why:** a service whose files are spread across the host is operated from memory. One directory
lets the release, an operator and a backup find all of it, and a release that edits only its own
lines cannot overwrite the operator's settings.

**Enforced by:** Administer. Missing Engineer control: the release script refuses a host whose
service directory lacks the compose file or a `.env` of mode 600.

### DE-3 (MUST) The production compose file sets restart, grace, log rotation and refuses to pull.
- `restart: unless-stopped`.
- `stop_grace_period` longer than the longest unit of work (SV-4), counting a client's retries:
  attempts times the per-attempt deadline, plus backoff. A client with 120-second deadlines and
  three tries outlasted a four-minute grace.
- Log rotation, either per service or once for the host (`{ "log-driver": "local" }` in
  `/etc/docker/daemon.json`, before the first container is created, so a compose file cannot forget
  it), sized to how long logs must be readable, not only to the disk.
- `pull_policy: never` on each service (or every `up` with `--pull never`), so a missing image
  fails rather than being looked up on a public registry.
- Bind mounts that must exist use the long syntax with `create_host_path: false`, so a missing file
  fails rather than becoming a root-owned directory.
- A database's healthcheck goes the way the service connects. The stock Postgres image runs its
  init scripts on a temporary server that listens only on the unix socket, so `pg_isready` without
  `-h` passes during initialisation and a first release's migration races it: use
  `pg_isready -h 127.0.0.1`.
- A healthcheck that takes a recovery action (DE-16) finishes inside its `timeout`: Docker kills
  the probe there, and nothing after that point runs. Each run is one short attempt; failures are
  counted across runs in a file, and the recovery fires after several in a row. It never fires
  during a drain (SV-4), which writes a marker the probe reads, or before the service has answered
  once since it started, so a slow start is not mistaken for a hang. The service
  clears that state when it starts, since the container's files outlive a restart.

**Why:** Docker's default ten-second grace kills work halfway; its default log driver never
rotates, and a container that runs for months fills the disk. Rotation at 10 MB × 3 kept about a
day of logs, and the first full day of a shadow comparison was gone before anyone read it. One
healthcheck ran `curl --retry 5 --max-time 10 ... || <recovery>` under a ten-second `timeout`: for
a server that accepted connections and never answered, the one case the recovery existed for, the
probe was killed before reaching it, and only a refused connection ever triggered it. On Docker
29.8.1 a probe of `sleep 6; touch x` under a two-second timeout never created `x`, and Docker
recorded "Health check exceeded timeout".

**Enforced by:** Engineer — a contract test over the production compose file (which can see
`pull_policy` but not a command-line flag); TS-7 for the grace period against the client's retry
settings; for a host-wide log driver, the host bootstrap's check of `daemon.json` (DE-11).

### DE-4 (MUST) A release checks the server first, validates configuration before touching the running service, watches the new container, and undoes itself if it does not stay up.
Undoing restores the previous image, `.env` and compose file, and is watched the same way. With
nothing to return to, the service is stopped rather than left crash-looping. The previous image is
the one the running container actually uses, read by id (its `.Image`) before anything is touched
and tagged again on the way back: not what `.env` names, which an interrupted release has already
changed, and not what a tag points to now, which may have moved. An id that is gone means there is
no way back.

A release script delivered over `ssh`'s standard input survives the session dropping. Bash reads
such a script as it runs it, so a dropped session would cut it off mid-release: the whole body is
one function, called on the last line. And once the session is gone, sshd closes the pipes of a
session with no terminal rather than sending a hangup, so the next write raises SIGPIPE in bash or
kills `docker compose`, whatever the HUP trap says: after its arguments are checked, the script
sends its output to a log on the host (`exec >>release.log 2>&1`), and only its exit status reaches
the caller. (PROPOSED)

**Why:** a release that touches the running service before checking the host and the configuration
can take it down for a problem it could have found first. One that does not watch the new container
reports success for a service that is crash-looping. After an interrupted release, `.env` named the
new image while the old one still ran, so a rollback that restored the previous `.env` would have
run the wrong image and stopped healthy replicas.

**Enforced by:** Engineer — the release script, rehearsed (DE-9). Splitting it so the server half
runs unchanged under the rehearsal keeps the rehearsal honest.

### DE-5 (MUST) Check the image before assuming anything about the container.
Which user it runs as (`docker run --rm --entrypoint id <image> -u`), its entrypoint (some base
images already run an init such as `tini`; do not add `init: true` on top; others start the service
as PID 1, DE-16), and the permissions the runtime command grants (TS-7).

**Why:** one service added a redundant init, and assumed its container ran as uid 1000 when the
base image's user was another uid; the assumption reached a second team before it was corrected.

**Enforced by:** Engineer, where the suite runs in the image and asserts its uid.

### DE-6 (SHOULD) A container runs as an unprivileged user.
`USER` in the Dockerfile, with the files it must write owned by that user.

**Why:** many base images run as root; a compromised service then owns everything mounted into it,
including the key it signs with (CR-1).

**Enforced by:** Engineer — the Dockerfile, and a test asserting the uid.

### DE-7 (SHOULD) A release refuses the revision the server already runs, unless told to.
Read what is running the way Compose reads the `.env` (`export`, spaces, quotes, CRLF, last line
wins) and refuse before anything is built or sent; an explicit flag (`--again`) releases it anyway.

**Why:** a release that repeats the running revision restarts every process for nothing, and is
usually a command that ran after the step it depended on had failed (SH-11).

**Enforced by:** Engineer — the release script, with a test.

### DE-8 (MUST) Trust a new server's host key only after checking it against its provider.
Never `StrictHostKeyChecking=no` or `accept-new`; a release script passes
`StrictHostKeyChecking=yes` whatever the local configuration says.

**Why:** the first connection to a host is the one a machine in the path can answer instead.
`accept-new` trusts whichever host answers first, and a local configuration can switch checking off
for a script that never asked.

**Enforced by:** Engineer — the flag in the script.

### DE-9 (MUST) Rehearse every path of a deploy script before relying on it.
Run the server-side part locally against stand-in images or the real image, under a renamed Compose
project so nothing real is touched, through each path: missing configuration, first start,
replacement, a container that dies after starting, rollback, failed rollback. Deliver the script
the way production does (over stdin, as `ssh` does): run as a file, it hid a `docker compose run`
that read the rest of the script from stdin.

A failure path passes only when it reached the step it targets: it asserts the release's own words
for that step ("api-1: restored"), not only its exit status, and a stand-in fails only as the
process it targets (a wrapper that checks the command it was given), never by replacing every
process's entrypoint.

An installer that users run is a deploy script too. Before a release is published, its installer
runs in a clean container, from the very files to be uploaded.

**Why:** release scripts run rarely and fail at the worst moment. Rehearsal found a rollback that
tried to pull from Docker Hub and left a broken image restarting. In another, the stand-ins for a
bad image and for one that dies after starting replaced every process's entrypoint, so the
migration failed first and the release exited 1 having replaced nothing: both put-back paths passed
in four seconds, and so did a failed rollback that exited through `set -e` before it stopped the
crash-looping replica. A desktop program's installer stopped halfway wherever no session bus
answered, because one failed query in a command substitution met `set -e` and `pipefail`. The gate
and CI had passed; installing the release's files in a container found it.

**Enforced by:** Engineer — a rehearsal script that runs every path in one command, required by the
ship (SH-13) when deploy files change.

### DE-10 (SHOULD) Narrow the runtime's permissions, and test them against what production mounts. (PROPOSED for Node)
Run with the runtime's permission model where it has one, granting what the service needs and
nothing else. Node's `--permission` governs the file system (`--allow-fs-read`,
`--allow-fs-write`), child processes and workers, but network access only as all or nothing; Deno's
`--allow-*` also grants network access per host. Grant what the model allows, and test the
production command's grants against the paths the compose file mounts (TS-7). A release's preflight
that checks a process's configuration runs under the same grants as the command it checks, held to
them by the same test: one preflight, started with a bare `node`, would have passed a configuration
that read a file outside the granted path, which the process would then refuse at boot.

Give the grants through the environment the runtime reads, set on each service, not on its
command: `docker compose run <svc> <command>` keeps the service's environment but replaces its
command, so an administrative tool run that way held no grants at all. Node 26.13.0 accepts
`--permission`, `--allow-fs-read` and `--allow-net` in `NODE_OPTIONS`. The contract test reads each
service's own environment, since one that declares `environment:` replaces the whole map a YAML
merge key (`<<: *app`) brought in (Compose 5.5.1). Keep the grants out of an image that also runs
the checks: under them npm, installed outside the project, failed with `ERR_ACCESS_DENIED`. The
rehearsal starts a process in each container and asks `process.permission` what it holds.

Two grants are not what they look like (Node 26.13.0). `--allow-net` takes no value:
`--allow-net=example.com` is accepted without complaint and a fetch to another host still
succeeds, so a host list there restricts nothing; without the flag, even a test server on loopback
cannot bind. `--allow-child-process` lets the process start programs the model does not govern: a
Node child inherited the parent's grants and was refused a file the parent could not read, but
`cat` read it. The grant cannot name which programs, so a process holding it can reach anything a
program in its image can. Grant it only to a service that must start a child, and confine that
service by its container and image instead.

To run the tests under production's grants, note that `node --test` runs each file in a child
process, so under `--permission` without `--allow-child-process` it fails with
`ERR_ACCESS_DENIED`. `--test-isolation=none` runs the files in the test process, under the same
flags as production; then keep every teardown assertion in `afterEach` (TS-3), since a failing
top-level `after` hook in that mode exits 0.

A child receives the grants through `NODE_OPTIONS`, which Node fills with the parent's permission
flags whatever environment the caller passes (Node 24.22.0, 25.2.1 and 26.13.0).
`spawnSync("sh", ["-c", "echo $NODE_OPTIONS"], { env: { PATH } })` printed them, and a caller's own
`NODE_OPTIONS` came back with them appended. A `node --permission --allow-fs-read=/tmp` started
from that shell could read the parent's directory as well as `/tmp`: it held the union of both
sets. So a shell test runner that a Node tool starts runs the suite under the tool's grants added
to its own, and a test meant to prove production's grants passes with grants production lacks. The
runner unsets `NODE_OPTIONS` before it parses or runs anything, and a test starts it from under a
granting parent and expects the refusal production would give, which kills a mutant that keeps the
variable (TS-5).

**Why:** a compromised or confused process can then reach only what it was meant to. The grant
lists drift from the mounts unless something compares them.

**Enforced by:** Engineer — the permission flags, the contract test, and a test runner that
starts from an empty `NODE_OPTIONS`.

## Hosts

### DE-11 (SHOULD) Every host starts from the same baseline, set up by a script.
Docker from the OS package, enabled at boot; the Compose plugin at the version the deploying
workstations use, its published checksum verified; a deploy user in the `docker` group (which is
root-equivalent, so the host's logins matter); one directory per service; nothing listening but
`sshd` unless a service needs a port; the clock synchronized (`timedatectl` reports it), because
signed credentials are refused beyond a small clock skew (CR-6). Verify a Compose plugin with a
real `up`/`ps`/`down` of a throwaway project: `docker compose config` never talks to the engine.

**Why:** a host set up by hand differs from the others in ways nobody recorded, so a release that
works on one fails on the next. A clock left to drift makes signed credentials fail (CR-6).

**Enforced by:** Administer. Missing Engineer control: a bootstrap script that does all of this and
verifies it.

### DE-12 (MUST NOT) Print anything from shell startup outside an interactive login shell.
Guard output with `[[ $- == *i* ]] && shopt -q login_shell`; put customisations in drop-in files
(`~/.bashrc.d/`, one concern each) rather than editing the distribution's files. After any change,
`ssh <host> true | od -c` prints nothing.

**Why:** `scp`, `ssh host command` and every release script read the same startup files; one stray
byte corrupts `scp`'s protocol and a script's output.

**Enforced by:** Engineer — the `od -c` check, run by the bootstrap after installing anything.

### DE-13 (SHOULD) A shared host is named for the host, and each service adds its status to the login.
An interactive login runs each service's status module from a drop-in directory, each in its own
session with no stdin and a five-second limit (`setsid -w timeout -k 1 5 ... </dev/null`), with a
failure or timeout noted and never able to hold up or end the login. A module prints a few lines,
reads only, uses no `sudo` and no network call that can hang, and never prints a secret. The
release installs its module. Host-wide files are versioned and installed by script, not by hand.

**Why:** whoever logs in to a shared host should see at once what runs there and what is wrong. A
module that read the terminal once stopped `timeout`'s process group and hung the login for good;
under `set -e`, one failing module logged the user out.

**Enforced by:** Engineer — the runner's `setsid`, `timeout` and `</dev/null`.

### DE-14 (SHOULD) HTTPS terminates at one proxy per host, and a service holds no public port.
One reverse proxy (Caddy, for example) owns ports 80 and 443 and the certificates. A service joins
the proxy's network, is addressed only by aliases prefixed with its own name, publishes no port
beyond loopback, and installs its site configuration from its release. The proxy changes only under
a lock, after validating the whole configuration offline with the change in place, and puts the
previous files back if the running proxy refuses it.

**Why:** a proxy bundled with each service means two public services cannot share a host, and a
worker with no public face cannot be given an HTTPS route without taking the ports.

**Enforced by:** Engineer — the site installer's validation and rollback, rehearsed; a contract
test in each service refusing a production compose file that publishes a port.

### DE-15 (SHOULD) Replicas roll behind the proxy without an unanswered request, and a test holds the timings to each other. (PROPOSED)
A replica being replaced fails the proxy's own health check as soon as it starts to drain, so the
proxy stops sending to it while it still answers. The timings depend on each other, and a test over
the compose file and the proxy's configuration holds them:
- the time the proxy takes to drop a draining replica, (check interval + check timeout) × failures
  needed, is shorter than the drain;
- at least two failed checks are needed, so one slow check never empties the rotation while the
  other replica is being replaced;
- the proxy's idle keep-alive is shorter than the application's own, so the proxy never sends on a
  connection the application has just closed;
- a new replica passes enough checks before it is sent traffic that one which dies soon after
  starting is sent nothing.

The release waits until the proxy answers with the new replica's name and release, watches it for a
while, and confirms it still answers before it replaces the next. It refuses to restart the
database: a changed database configuration (Compose's `config --hash` against the running
container's label) gets a window of its own.

**Why:** a liveness check that stays healthy through a drain keeps the replica in rotation until
its listener closes, and a POST then sent down a pooled connection gets the proxy's 502, since the
proxy retries only requests that never connected. With these timings held, one service answered
every one of about 55,000 requests under load through every roll and put-back of its rehearsal.

**Enforced by:** Engineer — the timing test, and the rehearsal under load (DE-9).

### DE-16 (MUST) The service's own process is never PID 1 in its container: an init runs first.
`init: true` on the service, or an image whose entrypoint is an init such as `tini`. Check which
whenever the base image changes (DE-5), since the entrypoint comes with the image. A SIGTERM
handler is no substitute: it lets the process stop when Docker asks, but nothing else in the
container can signal it.

**Why:** the kernel gives PID 1 no default action for a signal it does not handle. A service moved
from a base image whose entrypoint was `tini` to `node:26.13.0-slim`, whose entrypoint runs node in
its own place, and node became PID 1. On Docker 29.8.1 every stop then waited out the ten-second
grace and was killed (10.2 s, exit 137; with `--init`, 0.18 s and exit 143), so every release's
outage grew. The healthcheck restarted a hung server with `kill -s 15 -1`, since Docker does not
restart an unhealthy container, and that signals every process but PID 1: it reached nothing, and
the container ran on, unhealthy, with a SIGTERM handler or without one. Under `--init` the same
kill ended the container, and `restart` brought it back. A reviewer caught it; no check did.

**Enforced by:** Engineer — a rehearsal step (DE-9), required whenever the deploy files, the
Dockerfile or a compose file change (SH-13), that asserts three things against a throwaway copy of
the production stack:
- `/proc/1/comm` is an init (`docker-init` under `init: true`; `node-MainThread` without it);
- a stop ends the container with exit 143, not 137, and quickly. The exit code does not depend on
  the machine's load, as a time alone does;
- the healthcheck's own recovery command raises the container's restart count, and the service
  answers again. The exec's exit status is not the verdict: the container can go down under it.
  Running the command alone proves the kill, not the probe that must reach it, so the step also
  freezes the server with `SIGSTOP`, which no handler of its own can answer, shortens the probe's
  interval, and requires Docker's own probe to restart the container.

With `init: true` removed, each check failed when run alone: the stop gave exit 137 after 10.2 s,
and the kill restarted nothing.

**Prior art:** Docker's `--init` option, and `tini`'s own account of why it exists.
