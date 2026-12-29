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

## Songsterr

Songsterr search and import were removed on December 29, 2026 at the user's request. Its usage policy tells tools not to scrape pages or raw tab data, and Guitar Pro and MIDI download is a paid Plus feature, so results could never be imported directly. A Guitar Pro or MIDI file downloaded there still opens as a local music file. Do not add it back without the user's request and Songsterr's permission. The removed code is in Git before this change. [Usage policy](https://www.songsterr.com/ai.txt) · [Terms](https://www.songsterr.com/terms).

### Optional WebView2 design

The playback-only Windows host was implemented in 008-A.1 and is documented in [VIDEO_ENGINE.md](VIDEO_ENGINE.md). The provider handoff design below remains separate from video playback.

For a future Windows browser surface, evaluate a Win32 WebView2 controller and Wry's Windows backend in a `cfg(windows)` adapter behind an opt-in feature. Verify child-window focus, sizing and DPI with eframe, callback lifecycle, and accessibility before choosing the binding. Probe the Evergreen runtime when opening the optional surface. Keep offline startup and local imports independent of the probe and use a user-initiated external browser fallback if the runtime is absent. WebView2 creation and callbacks belong on the STA UI thread. Send bounded candidate data to the existing worker and keep preview and confirmation outside WebView callbacks. [Runtime distribution](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution) · [Threading model](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/threading-model) · [Wry](https://github.com/tauri-apps/wry).

Give playback and each supported provider separate app-owned browser profiles. Start with host objects and web messaging disabled. Any later authorized data handoff should use a narrow message schema, verify the sender and top-level origin on each message, bind it to a current user request, and invalidate it on navigation or close. Reject unsolicited downloads and keep cookie access and script injection outside the provider contract. Test missing runtime, redirects, frames, unexpected origins, stale or malformed messages, and disposal. Future YouTube playback should use the documented IFrame Player API and keep its playback permissions distinct from local recording metadata. No WebView2 runtime or browser bridge is installed by this work. [WebView2 security](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/security) · [Browser profiles](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/user-data-folder) · [YouTube IFrame Player API](https://developers.google.com/youtube/iframe_api_reference).

## GuitarProTabs.org

FretForge uses the site's public GET search form, tuning collection pages and individual song or tab pages. It reads result cards and their tab paginator with the Rust `scraper` 0.29.0 HTML parser (ISC). The adapter lives in `src/import/catalog/guitar_pro_tabs` and isolates links, page parsing and score handoff. It uses no API keys, hidden endpoints, browser scripting, browser runtime or conversion service. The site's public pages are a markup dependency and may change. The [robots policy](https://guitarprotabs.org/robots.txt) and [DMCA policy](https://guitarprotabs.org/dmca) apply. Public download availability does not establish redistribution rights.

The results show arrangement titles, artist when listed, file ID, file format, download count and any instrument labels published on the card. Exact collection matching uses the source's low-to-high open pitches with octave numbers. Currently published collections cover several six-string tunings, seven-string B standard, and four- and five-string bass. Only parts with matching reported pitches can satisfy combined instrument, tuning and string count filters. Custom or extended tunings outside these collections and independent string-count or difficulty filters are unavailable for this provider. It returns its published page order. The first 200 provider pages can be requested one at a time.

The details of a result offer **Preview and import**. Fetching a song URL lists its arrangements and waits for a selection. A selected tab page must advertise its own public Download action. Requests stay on the exact public HTTPS host and reject redirects. Catalog HTML is capped at 1 MiB per response. The shared transport uses public DNS validation, pinned public addresses, certificate validation, identity encoding, 30-second request limits and 5-second I/O limits. The download uses the existing input size and parser limits and accepts only supported Guitar Pro content. Both stages are cancellable between network operations. There are no automatic retries, background catalog polling or downloads for search results. Provider errors leave the active project intact. Local imports remain available if the site alters its pages or blocks access.

Windows verification used the production connector and a selected public GP3 file. Dark-theme search reached preview, synthesized Practice playback and native save. The saved project reopened in a fresh session. Light-theme verification resolved a song URL and displayed its distinct file choices. A separate live seven-string B-standard collection probe reported 30 arrangements and 52 matching parts. Synthetic fixtures cover malformed responses, cancellation, selected file validation and comparisons with a locally imported score. The live test exercised GP3 delivery. Other supported Guitar Pro formats use the existing importer and deterministic fixture tests.

## Catalog search

`import::catalog::Provider` is the page adapter interface. Each adapter interprets its own response shape and emits a `Page` with normalized `ResultItem` and `Track` records. `SourceId::capability()` describes each registered source and `supports()` exposes catalog search, result metadata, direct file retrieval, structured score retrieval, recording metadata and external navigation separately. `Coordinator::default()` enables GuitarProTabs.org. Each adapter publishes its page or error independently. The metadata result preserves the provider key and display name, source song ID, optional revision, optional titles and authors, original track indices, track links, and known tunings and instrument programs. Optional popularity, duration, recording, score format and import information remain independent.

`Coordinator::start`, `next_for` and `retry_for` are explicit actions in the desktop window. Its event loop drains `poll_event` to display a provider's progress, page or error as that provider finishes. The headless client can use `poll` to collect a whole batch. One background worker executes one provider request at a time, independently of the import worker. Successful pages from other providers remain available if one provider fails. `cancel` discards the outstanding generation, and a newer search replaces the pending request and starts when the old job drains. Cancellation is cooperative while a connection or read is blocked. Only eight successful pages are cached and entries become unusable after ten seconds. Catalog data and search text stay in memory. Exact provider, source ID and revision duplicates are suppressed while different revisions remain separate. Each provider keeps its own page cursor.

Catalog requests use the existing TLS verification, public-address connector, 30-second request budget, four-second DNS timeout, five-second connection and I/O boundaries, and `FretForge/0.1.0` User-Agent. Requests go only to the catalog website with HTTPS port 443, without redirects, proxies, credentials, compressed HTTP bodies or automatic retries. The body limit is 1 MiB. Metadata is bounded and kept out of project state. HTTP 429 reports a numeric Retry-After when supplied. Timeout and request failure paths do not change the active project.

The headless example is available via `cargo run --locked --example search_catalog -- "ARTIST OR SONG"`. Ordinary tests use synthetic fixtures and controlled responses.

### Desktop search and import

**Find Songs Online** opens from Home, Library and the source step of Import Song. Enter or Search submits the query. Editing inputs only changes the draft. The window filters by website, instrument, known guitar and bass tuning presets, and exact custom tuning. The list shows each song with its artist, instruments and tuning, its format and its download count. Unknown values say so. Each heading sorts the loaded rows both ways, and a third press restores the website's order. Sorting and filters are restored from local preferences. Select a row to see its file and tracks in the side panel, which moves below the list in a narrow window. Use the arrow keys from a focused row to inspect adjacent results. Loading another page preserves the selected row. The app opens a public source or track link in the browser only after an explicit action.

Catalog search and score retrieval have independent capabilities. The desktop shows **Preview and import** only when the result and an installed adapter both declare supported retrieval. That action binds the selected result to the adapter and passes its validated candidate through the import worker. The shared preview supports track selection and arrangements and the existing project replacement guard. The controlled downloadable-provider test uses an original encoded MIDI fixture. No catalog search fetches score or recording bytes.

The general direct-file source routes GuitarProTabs.org song and tab links to the named provider. Ultimate Guitar and GTPTabs score URLs remain unavailable for live import. Community project and repository sources remain planned.

## Other websites checked

Read from the websites themselves on 2026-12-29. Adding one needs the user's approval, and its rules read again.

| Website | Finding |
| --- | --- |
| Mutopia Project | Skipped by the user on 2026-12-29. All music is public domain or Creative Commons. About 395 guitar pieces, with MIDI files that already import. |
| ClassTab | About 4,000 classical guitar tabs in plain text. It would need a text tab reader. No license was found. |
| The Session | Traditional tunes through a documented API, in ABC format. It would need an ABC reader. The data license is not confirmed. |
| Ultimate Guitar | Not usable. Its terms forbid robots and extraction. |
| GTPTabs, GProTab.net | Not usable. `robots.txt` blocks search, storage or upload folders. |
| 911tabs | Not usable. `robots.txt` blocks search. |
