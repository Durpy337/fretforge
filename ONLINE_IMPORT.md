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

## Songsterr access

The December 19, 2026 review identified three documented access paths.

| Surface | Capabilities and integration decision |
| --- | --- |
| Public search API | Implemented for 007-C.1. Catalog search by artist and title can return instrument, tuning and indexed revision metadata. The public schema supplies neither an exact song-ID lookup nor score or synchronization payloads. |
| Official MCP | Account-authorized OAuth access to tracks, song form and bars in Tabtext. Songsterr explicitly excludes file export from MCP. The public documentation does not establish a complete standalone score import contract or a revision-specific recording map for FretForge. |
| In-product export | Authorized Guitar Pro and MIDI download under applicable plan and use limits. Open a downloaded file using Local music file. |

[Public search schema](https://www.songsterr.com/openapi.json) · [Official MCP guide](https://www.songsterr.com/ai-assistants) · [MCP operation notes](https://www.songsterr.com/llms.txt) · [Export help](https://www.songsterr.com/help#can-i-download-a-tab-for-offline-use) · [Usage policy](https://www.songsterr.com/ai.txt) · [Terms](https://www.songsterr.com/terms).

The reviewed downloader reads site state for song, revision, image and track part coordinates and retrieves one JSON document per part from CDN infrastructure with a fallback. Its MIT notice applies to the converter code. The provider's usage policy directs tools to documented interfaces and excludes scraping pages or raw tab data. FretForge keeps live score retrieval disabled. [Reference implementation at the reviewed revision](https://github.com/Metaphysics0/songsterr-downloader/tree/d74a6d705419391502e4a1ca6c16e38473c77ad0).

The desktop Songsterr choice identifies documented HTTPS song, track and revision paths offline. Query strings and fragments are excluded from identity and saved attribution. The track index in a page link is zero-based and distinct from a JSON part ID. Already obtained authorized JSON can be opened and previewed directly. No Songsterr network requests are sent from the dialog. [Local JSON workflow](IMPORTERS.md#songsterr-revision-json).

The public descriptions do not establish a revision-specific sync map, a start offset with validated units, or a list of interchangeable backing recordings for imported scores. Explicit local YouTube references stay inert. A URL alone does not establish synchronization. Milestone 008 owns authorized playback and editing of validated sync markers.

`import::providers::Metadata` carries normalized evidence from a validated score source. If a live score contract becomes available, reuse the 007-A connection restrictions and the one-job workflow. Keep metadata resolution, selected-track retrieval, score validation, conversion and preview as separate phases.

## Catalog search

`import::catalog::Provider` is the page adapter interface. Each adapter interprets its own response shape and emits a `Page` with normalized `ResultItem` and `Track` records. `SourceId::capability()` describes each registered source and `supports()` exposes catalog search, result metadata, direct file retrieval, structured score retrieval, recording metadata and external navigation separately. `Coordinator::default()` enables Songsterr. The metadata result preserves the provider key and display name, source song ID, optional revision, optional titles and authors, original track indices, track links, and known tunings and instrument programs. Optional popularity, duration, recording, score format and import information remain independent. Songsterr catalog results report import unavailable and leave unknown values absent. An indexed revision is evidence for the track link, with no corresponding score payload.

`Coordinator::start`, `next_for` and `retry_for` are explicit actions in the desktop window. Its event loop drains `poll_event` to display a provider's progress, page or error as that provider finishes. The headless client can use `poll` to collect a whole batch. One background worker executes one provider request at a time, independently of the import worker. Successful pages from other providers remain available if one provider fails. `cancel` discards the outstanding generation, and a newer search replaces the pending request and starts when the old job drains. Cancellation is cooperative while a connection or read is blocked. Only eight successful pages are cached and entries become unusable after ten seconds. Catalog data and search text stay in memory. Exact provider, source ID and revision duplicates are suppressed while different revisions remain separate. Each provider keeps its own page cursor.

Songsterr OpenAPI 0.3.2 documents `GET https://www.songsterr.com/api/search`. The adapter encodes title or artist as `pattern` (250 characters), `inst` for guitar, bass or drums, `tuning`, `difficulty` (easy, intermediate or hard), and `latest` for latest-revision ordering. Popularity is the default ordering after text matching and `stats=true` requests counters. `from` and `size` use at most 250 records and stop at `from + size = 9999`. The adapter uses the source page count even when local filters or duplicate suppression leave fewer displayed songs. String count and the generic Other instrument filter are local. Unknown properties are ignored. Absent fields and invalid optional track indices stay unknown. Chord-only entries link to the chords page. Track links use the original zero-based index and append the revision when provided. A missing revision means the site can open a more recent revision with a different order. Readable ASCII slugs are generated from artist and title. The site identifies the song by numeric ID and canonicalizes alternative slugs. Remote URLs from response fields are ignored. [Songsterr OpenAPI](https://www.songsterr.com/openapi.json).

The API expresses tunings as MIDI semitone numbers in high-string-first physical order. Convert each vector once to native low-string-first order, retaining octave, duplicated strings and reentrant arrangements. A familiar label comes from an exact match with the existing instrument presets. Custom results expose the actual pitch vector. Filters for tuning, string count, difficulty and instrument must agree on the same track. A tuning-only Songsterr query uses guitar and bass tracks as documented. Tracks with unknown filter attributes do not match that filter. The full track list remains available for inspection. Catalog tuning is source metadata and establishes no feasibility for a calculated alternate arrangement.

Catalog requests use the existing TLS verification, public-address connector, 30-second request budget, four-second DNS timeout, five-second connection and I/O boundaries, and `FretForge/0.1.0` User-Agent. Requests go only to the fixed search endpoint with HTTPS port 443, without redirects, proxies, credentials, compressed HTTP bodies or automatic retries. The body limit is 1 MiB, with up to 256 tracks per song and 1,024 per page. Metadata is bounded and kept out of project state. Requests are paced at one attempted search per second. HTTP 429 reports a numeric Retry-After when supplied and enforces the wait. Otherwise it applies a ten-second wait before a manual retry. Timeout and request failure paths do not change the active project.

The headless example is available via `cargo run --locked --example search_catalog -- "ARTIST OR SONG"`. The 007-C.1 Windows metadata request for `JS Bach` returned three records with one, one and four tracks through the production connector. Ordinary tests use synthetic fixtures and controlled responses. Additional authorized adapters are planned for 007-C.3.

### Desktop search and import

**Find Songs Online** opens from Home, Library and the source step of Import Song. Enter or Search submits the query. Editing inputs only changes the draft. The window offers provider and difficulty filters, known guitar and bass tuning presets, exact custom tuning, string count, and provider ordering. Table headings sort loaded rows. Column visibility and widths, sorting, and filters are restored from local preferences. Select a row to inspect tracks, matching tuning, source revision, and known recording availability. Use the arrow keys from a focused row to inspect adjacent results. Loading another page preserves the selected row. The app opens a public source or track link in the browser only after an explicit action.

Catalog search and score retrieval have independent capabilities. The desktop shows **Import to preview** only when the result and an installed adapter both declare supported retrieval. That action binds the selected result to the adapter and passes its validated candidate through the import worker. The shared preview supports track selection and arrangements and the existing project replacement guard. The controlled downloadable-provider test uses an original encoded MIDI fixture. The production Songsterr adapter serves metadata and source links, and its results offer compatible local import options. No catalog search fetches score or recording bytes.

The 007-C.2 Windows smoke checked a live `JS Bach` search that returned 25 Songsterr metadata results and verified synthesized playback continued during a search. It also verified the six-, seven- and eight-string selectors, both themes, narrow resizing and existing local import entry points. Connection failure, manual retry and a downloadable MIDI preview passed in a separate simulated provider run. The smoke inspected source links without launching a browser.

The source registry identifies Songsterr, Ultimate Guitar, GTPTabs and GuitarProTabs URLs as unavailable for direct retrieval. Community project and repository sources remain planned. Those entries cannot start requests.

