# Online score import

Milestone 007-A enables **Direct music file URL** in Import Song. Paste a public HTTPS link that you have permission to use and select **Download to preview**. FretForge checks the response as Guitar Pro 3–8 or Standard MIDI type 0/1 with PPQ timing. Direct links can be extensionless. A bounded HTTP filename hint and the MIME type have no authority over format detection. The existing preview handles compatibility warnings, track filtering and optional pitch-preserving MIDI guitar arrangement. The final import uses the unsaved-project guard and opens an unsaved project in Practice. Saving it as an .ffsong makes the imported music available offline.

## Architecture

- `import::sources` describes capability, availability and input types. `import::online::identify` classifies known provider hosts and likely score paths without connecting. For other URLs, the direct-file workflow checks the response only after explicit confirmation.
- `import::online` validates the URL and independently bounds HTTP response headers, redirects and body reads. Its transport receives only policy-checked addresses. The module hands the bytes to `import::workflow::Candidate`, which shares format detection, conversion and validation with local imports. There are no online-specific musical parsers.
- The dialog runs retrieval and parsing on the existing single worker. It shows connection, byte progress and score validation. A failed request can be retried manually. Cancellation is cooperative across request and read boundaries and before parsing. A blocking operation may take until its timeout to return, and a parser already running may finish. The worker discards canceled results and remains occupied until the task drains.
- The response stays in memory. It creates no temporary or cached score files. Native project links, HTML pages and embedded-resource links have no import route through this retriever.

## Network policy

The client accepts HTTPS on port 443, with one GET per hop and at most four same-origin redirects. Every hop repeats URL and address checks. It rejects userinfo, local hostnames, loopback and private destinations, link-local addresses, reserved and documentation ranges, address translation prefixes and other special-use addresses. For DNS, the resolver checks the addresses returned by the OS and passes the resulting socket addresses directly to the connector for that request. A mixed public and blocked result fails closed. It checks at most 64 results and supplies at most 16 addresses. It makes absolute domain lookups to avoid local search suffixes. Each hop has a fresh client and socket policy. This is an IP-address policy. Installations with special network routing should enforce their own egress rules as well.

FretForge uses [ureq 3.6.0](https://docs.rs/ureq/3.6.0/ureq/) under MIT or Apache-2.0, with its Rustls stack and bundled WebPKI trust roots. TLS validates the original host and certificate chain. The resolver extension is unversioned upstream, so the dependency is pinned and the connection path must be rechecked when upgrading it. [Reqwest's blocking builder](https://docs.rs/reqwest/latest/reqwest/blocking/struct.ClientBuilder.html) was evaluated. Ureq provides the needed resolver hook and per-read timeouts with a synchronous client, without a Tokio runtime. The Rustls dependency in the lockfile is MIT, Apache-2.0 or ISC.

The client connects directly and ignores system and environment proxies. Cookie handling, HTTP compression and HTTP authentication are disabled. No browser session, referrer, account access, automatic retry or telemetry is used. Requests identify the application as `FretForge/0.1.0`. Signed URLs can be used for explicit direct downloads. The server receives their path and query as part of the request. Neither is logged by FretForge or stored in provenance. The dialog shows the origin and, where supplied, a bounded simple filename from the server for the current preview. Native attribution retains the source type, detected format, HTTPS origin and retrieval time in Unix seconds, using the existing format 2 field. URL fragments and response filenames are excluded from saved provenance. Author, contributor, copyright and licensing details remain sourced from the score.

## Resource limits and errors

| Resource | Limit |
| --- | --- |
| Input URL | 8,192 bytes |
| HTTP response headers | 16 KiB |
| OS DNS wait | 4 seconds |
| Connection timeout | 5 seconds |
| Individual reads and writes | 5 seconds |
| Overall retrieval, including redirects and reading the body | 30 seconds |
| Redirects | 4, within the same HTTPS origin |
| Active downloads | 1 in the import dialog |
| Active OS DNS calls | 1 process-wide, including a timed-out call that has yet to return |
| HTTP response payload | 2 MiB legacy Guitar Pro or BCFZ, 8 MiB MIDI, 16 MiB BCFS, 64 MiB modern Guitar Pro ZIP |
| Filesystem scratch usage | None |

The downloader enforces body limits while reading and checks any declared length. It requests identity transfer content and rejects HTTP content compression. GPX and ZIP remain subject to their separate parser limits, including 16 MiB expanded GPX, 256 MiB declared ZIP expansion and a 4 MiB ZIP score document. Only the score XML is decoded from the ZIP. See [importer limits and format compatibility](IMPORTERS.md). The importer distinguishes HTTP statuses, blocked destinations, DNS and TLS failures, timeouts, interrupted bodies, webpages and score errors. Network messages omit the URL and the server's error body.

Servers that require private networking, proxies, a custom trust root, credentials, HTTP compression or a cross-origin redirect can be handled through the normal authorized download and local-file workflow. For an allowed cross-origin download, confirm the final URL yourself and enter it directly.

## Verification

`cargo test --locked --lib import::online` uses the original Quarter Deck MIDI and Harbor and Beacon Guitar Pro studies. It compares complete normalized native musical data for local and retrieved bytes. Controlled responses cover redirects, unsafe destinations, wrong MIME types, oversized bodies, truncation and cancellation. A loopback HTTP test exercises actual response framing and inactivity. The separate native Windows smoke used an isolated HTTPS fixture server and test root. See [handoff results](HANDOFF.md#milestone-007-a-complete).

## Provider adapter requirements

For future providers, start with an explicitly selected source, its stable capability ID and a validated provider-specific input. Confirm the documented access method, authorized content scope, authentication and redistribution terms. Return bounded downloaded score bytes and safe provenance to the shared candidate pipeline. Retain any source version and attribution available. Surface access denied, unavailable, canceled and rate-limited results before musical parsing. Preserve the one-job lifecycle and [import fidelity standards](IMPORT_FIDELITY.md).

Songsterr documents account-authorized MCP access for AI apps to find, read and edit tabs. The public page does not establish a FretForge-native authorized score-file export API. Its Help and terms describe in-product Guitar Pro and MIDI exports, personal-use limits and Plus access. Milestone 007-B.1 adds an [explicit local JSON interpreter](IMPORTERS.md#songsterr-revision-json) outside the URL retrieval path. Milestone 007-B.2 should establish explicit authorization and fidelity for any programmatic retrieval before enabling it. Authorized in-product export followed by Local music file import remains available. [Songsterr MCP documentation](https://www.songsterr.com/ai-assistants), [export help](https://www.songsterr.com/help#can-i-download-a-tab-for-offline-use), [terms of service](https://www.songsterr.com/terms).

The source registry identifies Songsterr, Ultimate Guitar, GTPTabs and GuitarProTabs URLs as unavailable for direct retrieval. Community project and repository sources remain planned. Those entries cannot start requests.

