# 11 Data protection

**Sensitive data** here means secrets (passwords, tokens, keys) and personal data: names, dates of
birth, addresses, phone numbers, email addresses, account numbers, government identifiers, health
and financial details, and anything that identifies a person together with their circumstances.
Internal surrogate keys are not sensitive on their own. A project under a regulation (HIPAA, GDPR,
PCI DSS) reads this chapter as a floor.

### DP-1 (MUST NOT) Put sensitive data into a repository, a commit message, `docs/`, or test fixtures.
Test data uses obviously synthetic values.

**Why:** one project found a real account number copied from a legacy code comment into its
fixtures.

**Enforced by:** Engineer for secrets (SH-12); Administer for personal data, which patterns do not
find. No practical Engineer control for personal data: telling a real value from a synthetic one
needs knowing where it came from, and SH-12's digests catch only values already known.

### DP-2 (MUST) Secrets reach a server from a person, not through an agent session.
Whoever issues a token or key hands it to a person, who writes it into the server's configuration
(for example a `.env` with mode 600, gitignored, and kept out of every image). An agent works with
variable names and never reads, prints or relays a secret's value.

**Why:** a session's transcript is not a secret store (AG-9).

**Enforced by:** Administer. Missing Engineer control: a pre-tool-use hook refusing agent commands
that read `.env` files or print secret variables (AG-9).

### DP-3 (MUST NOT) Put sensitive data in a log line, an error message or an alert.
Log keys, routes, operation names and codes. An error names the route, not the path; the code, not
the message; never a response body. The route is the pattern the router matched (`/accounts/:id`),
never the path the client sent, whose parameters are the client's text. In Hono 4.13.23 that is
`routePath(c)` from `hono/route`, which names whatever was running when the error was thrown: a
middleware that throws before `next()` gives its own pattern (`/*`), never the value. A test
requests a throwing route with an email-shaped parameter and asserts no line holds it. A comparison
that explains a difference names its kind from a closed set (TS-12), which cannot carry a value. A
refusal from another system is described by the request members it names, never by its messages:
validation frameworks' messages quote the value sent. A member path names only keys the schema
declares: a key of a record or map is the sender's data (a username, a token), however much it
looks like a member name. A library's throwing constructor or validator may quote the value it
refuses, even on the program's own data: call its non-throwing companion and return the program's
own error, which names the kind of value and not the value (ER-4), with a test that a refusal's
error carries no part of the input.

A secret the program holds (a password, a key, a token) has a type of its own that printing does
not open, made where the secret enters (Eliminate). In TypeScript that is a class that keeps it in
a `#private` field, with one method that hands it out. On Node 26.15.1 an object holding such a
password printed only the class's name in its place through `console.log`'s formatter, `showHidden`
included, and `{}` through `JSON.stringify`; an ordinary field, and TypeScript's `private` is one,
printed the password in both. A test prints the object that holds the secret, not only the secret's
own type, and looks for the value.

A logger whose field types admit no free text does not keep free text out by its types alone.
TypeScript checks excess properties only on an object literal (6.0.3 and 7.0.2), so
`const f = { backend, name }; log("x", f)` compiles, and a logger that spreads its fields sends
`name`, and can overwrite its own `event` key. The logger copies only the declared keys, from a
table typed `{ readonly [K in keyof Fields]-?: true }` so that a key left out fails to compile, and
writes its own keys last. Types do not reach run time either: a field declared a number can arrive
as a string from an untyped SQL row. So the logger writes a string only in a field whose declared
type gives it a shape (a closed set, a pattern it checks) and withholds any other string. Its test
passes a variable holding an extra key: a `@ts-expect-error` test written as a literal passes
either way. The same holds for any alert, notification or telemetry payload built by spreading.

An event name typed `<E extends string>` is held to literals by
`{} extends Record<E, true> ? never : E`, which refuses `string` and every template pattern and
accepts any union of literals. The common `string extends E ? never : E` does not: a template built
from a `string` infers as the pattern `` `a.${string}` ``, which it lets through (TypeScript 6.0.3
and 7.0.2). The test's interpolated value is typed `string`: built from a `const` literal, the
template is a literal too, and the test passes under either guard.

**Why:** logs and alerts travel further than the data's own store, to people and systems with no
right to it. URLs carried account numbers into one service's error messages. Another built a date
from its own records with a library constructor whose message quotes the text it refuses; its work
loop records a thrown cause as text, so a malformed birth date would have reached monitoring.
Review caught it before commit.

A library that opens encrypted archives keeps the password inside its archive type. With the
printing its language writes by itself, one debug print of an archive would have shown the
password.

**Enforced by:** Engineer, partly: ER-1's error type is built from the program's own words, so an
error value cannot carry outside text unless someone puts it there. Administer for the rest.
Missing Engineer control: a lint rule refusing a log, error or alert call whose arguments include a
response body, a URL's path or query, or a caught error's `message`.

**Prior art:** the OWASP Logging Cheat Sheet.

### DP-4 (MUST) Read only the lines of a configuration file you need.
Status scripts, deploy scripts and diagnostics check for a variable's presence or read a non-secret
one (a URL, a mode); they never dump the file.

**Why:** a configuration file keeps its secrets beside its settings, so a script that dumps it
prints every secret to a terminal, a log or an agent's transcript (AG-9).

**Enforced by:** Administer. Missing Engineer control: a check over the status and deploy scripts
refusing `cat`, `source` or a whole-file read of an environment file.

### DP-5 (SHOULD) Send a notification the least data that identifies its subject.

**Why:** a notification is copied to phones, mail and chat services the data's own store never
reaches, and whatever it carries stays there.

**Enforced by:** Administer. Missing Engineer control: a test that each notification's fields come
from an allowed list of keys and codes, with no free text.

### DP-6 (MUST) A credential goes in a header or a body; where one must travel in a URL, nothing that logs the URL keeps it.
Some cannot move: a browser's `EventSource` cannot set a header, an identity provider returns a
token in the query string, some bot APIs put the token in the path. For each, every place the URL
can be written down removes the credential:
- the reverse proxy, which may log the URI of a request it could not complete even with no access
  log configured. In Caddy a site's `log` configures only its access log; the error log, which
  writes the URI and headers of every request answered with a 5xx, goes through the default
  logger unfiltered. The filter deleting the parameter goes on `log default` in the global
  options, and the site gets a bare `log`, which sends its access entries through that logger;
- the service's own errors: some runtimes' `fetch` errors quote the full URL (Deno's do; Node's
  usually name only host and port, but do not rely on it), so an error from such a call is rebuilt
  from the status and the answer, never from the underlying error. Masking is not enough: an echo
  carries the token percent-encoded or JSON-escaped, in shapes no mask knows;
- the browser: the page strips a returned token from the address before anything else runs, and is
  served with `Referrer-Policy: no-referrer`. A test reads that header from the page as served
  through a live upstream: in Caddy, a site-wide `header` with no matcher runs after a path's own
  and overwrites it, so a site-wide value is given as a default (`?Referrer-Policy`); and Caddy's
  own error answer carries neither (SV-32), so a test against a dead upstream sees nothing.

Prove it by grepping the proxy's and the service's output for a real token after an aborted request
and an unreachable upstream. Three traps make that proof vacuous: a runtime may refuse a blocked
port before connecting, with no URL in its message (take a free port from a listener you open and
close); `String(e)` and `e.message` omit the `cause` that quotes the URL; and a proxy may log a 4xx
below its default level (Caddy does), so the token is sent while the upstream is down.

**Why:** a URL is copied into logs, histories and referrers by software that treats it as an
address. One service's first deployment had no access log and still wrote browser stream tokens
into its proxy's log on every closed tab. Another filtered its site's log and still wrote every
token sent during a deploy's restart window, when each request was a 502: on Caddy 2.11.4 and
2.11.7 a token in the query of a request to a dead upstream appeared once, in the error log, with
the filter only on the site, and not at all with it on `log default`.

**Enforced by:** Engineer — a contract test holding the proxy's filter to the parameter names the
code reads, and transport tests proving an unreachable upstream's error omits the token.

### DP-7 (SHOULD) A document from outside is rendered with no network, and a test proves it.
A service that turns another system's HTML into a PDF or image runs the renderer with every request
refused, loopback and IP literals included (for Chromium, both `--host-resolver-rules="MAP *
~NOTFOUND"` and a dead proxy with loopback not bypassed), and a throwaway profile. A test serves
the page an image from a loopback server and asserts it was never fetched; the test fails with
either block removed (TS-5).

**Why:** the page is the other system's to write. With network it can make the host fetch internal
addresses (the server-side request forgery class of CVE-2022-35583), or report when a document was
opened. Mapping DNS alone looks sufficient and is not: an IP literal needs no name.

**Enforced by:** Engineer — the renderer's flags and the test.

### DP-8 (RETIRED 2026-10-14: a duplicate of AG-9, which covers agents' tool output.)
