# Sui Documentation Audit Report

**Date:** 2026-05-17  
**Auditor:** Capy (automated audit)  
**Scope:** `~/code/sui/docs/content/` (510 files) against codebase at `ca9d0e74251f5901ba29db89dcc71e79dd54fefd` (`ca9d0e7425`)  
**Binary used:** `sui` v1.67.2 (default via `suiup show`); codebase audited from current `main`

---

## Changelog Since Previous Audit (2026-05-10)

Previous audit: **12 issues**.  
Current audit: **10 issues**.

### Fixed since last audit

1. **zkLogin main integration guide no longer defaults to Devnet** — `index.mdx` now uses Testnet (`FULLNODE_URL = 'https://fullnode.testnet.sui.io:443'`).
2. **Gasless stablecoin allowlist guidance is no longer anchored to a merged PR** — the doc now points readers to protocol-config-based allowlist logic.
3. **CLI overview now includes `sui external-keys`** — `references/cli.mdx` lists the external signer entry point.
4. **DeepBook Predict contract info page now prominently includes the public server URL and a curl example.**
5. **`references/sui-move.mdx` now explains the `sui move summary` regeneration process.**

### Still open from last audit

1. **`client.mdx` still lacks examples for several shipped client commands.**
2. **zkLogin demo still defaults to Devnet in its `.env` example.**
3. **`completion` still has no dedicated docs page.**
4. **`fire-drill` still has no dedicated docs page.**
5. **Custom indexer guide still labels the 30-day HTTPS checkpoint endpoint as the recommended starting point.**

### New / newly surfaced issues in this audit

1. **Full node docs incorrectly claim `enable-index-processing: false` disables JSON-RPC.**
2. **Full node docs point readers to a template for the “complete list” of `rpc` options, but the template does not contain that list and code now exposes additional `RpcConfig` fields.**
3. **A stale duplicate exchange-integration guide remains in the repo, unlinked from the sidebar but still shippable/searchable.**
4. **DeepBook Predict docs now have warning metadata, but the `last_verified` date is over a year old (`2025-04-16`) and the entire surface is still pinned to a dated Testnet branch.**
5. **Canonical `MystenLabs` casing is still inconsistent in several GitHub URLs outside the CLI overview page.**

---

## Summary

Found **10 issues** across operator docs, CLI docs, integration guides, and content-quality checks.

| Severity | Count |
|----------|-------|
| High     | 1     |
| Medium   | 6     |
| Low      | 3     |

---

## HIGH Severity

### 1. Full node docs claim `enable-index-processing: false` disables JSON-RPC, but code still serves HTTP RPC
- **Category:** Config / Operator docs
- **File:** `docs/content/operators/full-node/sui-full-node.mdx` (lines 108–112)
- **What’s wrong:** The doc says operators can “disable JSON-RPC” by adding:
  ```yaml
  enable-index-processing: false
  ```
  That is not what the node config does. In code, `enable_index_processing` controls whether the JSON-RPC index store is maintained (`crates/sui-config/src/node.rs:95`, `crates/sui-node/src/lib.rs:654`), but the HTTP RPC server is still started from `config.json_rpc_address` (`crates/sui-config/src/node.rs:75`, `crates/sui-node/src/lib.rs:2600`).
- **What it should say:** Reword this section to say that `enable-index-processing: false` disables index maintenance / indexed query support, not the HTTP JSON-RPC listener itself. If the intended recommendation is to stop exposing JSON-RPC, the docs need the real mechanism (or an explicit note that there currently is no config switch for that and operators must gate the listener externally).
- **Impact:** Operators can believe they removed JSON-RPC exposure when they actually only disabled indexing. That is an operational and security-signaling bug, not just a wording nit.

---

## MEDIUM Severity

### 2. Full node docs point to the YAML template for the “complete list” of `rpc` options, but the template does not contain that list
- **Category:** Config / Operator docs
- **Files:**
  - `docs/content/operators/full-node/sui-full-node.mdx` (line 106)
  - `crates/sui-config/data/fullnode-template.yaml` (lines 8–9)
  - `crates/sui-config/src/rpc_config.rs`
- **What’s wrong:** The docs say “Refer to the full node YAML template for the complete list of available `rpc` options.” The template does not contain an `rpc:` block at all; it only shows top-level legacy fields like `json-rpc-address` and `enable-event-processing`. Meanwhile the actual `RpcConfig` includes additional fields such as `max_json_move_value_response_size`, `index_initialization`, `authenticated_events_indexing`, and `display` (`crates/sui-config/src/rpc_config.rs:51,55,65,69`).
- **What it should say:** Either add a real `rpc:` example block to the template, or change the docs to point at the source schema / a dedicated config reference instead of the template.
- **Impact:** Operators looking for supported RPC knobs will miss real runtime controls and assume the docs/template are exhaustive when they are not.

### 3. `client.mdx` still omits examples for several commands that ship in `sui client --help`
- **Category:** CLI commands & flags
- **Files:**
  - `docs/content/references/cli/client.mdx`
  - `docs/content/snippets/console-output/sui-client-help.mdx` (lines 17, 33, 39, 48, 50, 52, 54)
  - `crates/sui/src/client_commands.rs` (for example `party-transfer` at line 316, `send-funds` at line 383, `test-publish` at line 453, `test-upgrade` at line 465)
- **What’s wrong:** `sui-client-help.mdx` advertises `execute-combined-signed-tx`, `party-transfer`, `send-funds`, `test-publish`, `test-upgrade`, `serialized-tx`, and `serialized-tx-kind`, but `client.mdx` still has no matching examples for any of them (`grep` against `client.mdx` returns no occurrences).
- **What it should say:** Add at least a one-command example for each shipped command, with links out to detailed guides where appropriate (for example package-management docs for `test-publish`/`test-upgrade`).
- **Impact:** The main client CLI reference is still incomplete, so users hit `--help` output for real commands that have no reference-page examples.

### 4. zkLogin demo still defaults to Devnet even though the main zkLogin guide was corrected to Testnet
- **Category:** Code examples
- **Files:**
  - `docs/content/sui-stack/zklogin-integration/zklogin-demo.mdx` (lines 171–172)
  - `docs/content/sui-stack/zklogin-integration/index.mdx` (lines 44–45)
- **What’s wrong:** The demo `.env` still ships with:
  ```bash
  VITE_NETWORK=devnet
  VITE_SUI_GRPC_URL=https://fullnode.devnet.sui.io:443
  ```
  The main integration guide now correctly uses Testnet. The docs are internally inconsistent, and the demo still nudges readers onto the most reset-prone public network.
- **What it should say:** Default the demo to Testnet, with Devnet called out only as an opt-in choice for cutting-edge features.
- **Impact:** Builders following the demo are still likely to end up on Devnet and lose state on reset.

### 5. A stale duplicate exchange-integration guide still ships in the repo
- **Category:** Duplicate / stale documentation
- **Files:**
  - Active page: `docs/content/operators/exchange-integration.mdx` (sidebar entry at `docs/content/sidebars.js:669`)
  - Stale duplicate: `docs/content/references/exchange-integration-guide.mdx`
- **What’s wrong:** The old guide still exists as a docs page even though the sidebar only points to the operator page. The duplicate page still contains older JSON-RPC/Rust examples such as `SuiClientBuilder` (`references/exchange-integration-guide.mdx:155–161`) and the older `suix_getBalance` curl example (`lines 124–131`). It is easy for search results or direct links to land readers on the stale page.
- **What it should say:** Remove it, redirect it, or clearly mark it as superseded and keep only one maintained exchange integration guide.
- **Impact:** Users can reach a stale copy with different guidance than the maintained page.

### 6. Custom indexer guide still labels the 30-day HTTPS checkpoint source as “Recommended”
- **Category:** Data access / indexing docs
- **File:** `docs/content/develop/accessing-data/custom-indexer/build.mdx` (lines 392–410)
- **What’s wrong:** The page labels this as the recommended startup path:
  ```sh
  cargo run -- --remote-store-url https://checkpoints.testnet.sui.io --streaming-url https://fullnode.testnet.sui.io:443
  ```
  but a few lines later it explicitly states that public HTTPS checkpoint endpoints retain only the most recent 30 days and that full-retention backfills should use `--remote-store-gcs`.
- **What it should say:** Make GCS the production/default recommendation and position the HTTPS endpoint as the simpler recent-data-only option.
- **Impact:** Indexer builders can follow the “recommended” path and only discover later that it cannot satisfy full-history backfills.

### 7. DeepBook Predict docs now warn about branch pinning, but the freshness marker is still over a year old
- **Category:** Documentation freshness / coordination-required content
- **Files:**
  - `docs/content/onchain-finance/deepbook-predict/deepbook-predict.mdx` (lines 16–17, 22, 26)
  - `docs/content/onchain-finance/deepbook-predict/contract-information.mdx`
- **What’s wrong:** The docs now clearly say they are pinned to `predict-testnet-4-16`, which is an improvement. But the frontmatter still says `last_verified: 2025-04-16`, while this audit is on 2026-05-17. That means the freshness marker is already stale by more than a year, and the entire doc set still depends on a dated Testnet branch.
- **What it should say:** Refresh the verification date and explicitly re-validate the package IDs / source branch with the DeepBook Predict owners, or move the content under a more obviously temporary preview label.
- **Impact:** Readers see a `last_verified` marker that now undermines trust instead of increasing it.

---

## LOW Severity

### 8. `completion` still has no dedicated docs page
- **Category:** CLI commands & flags
- **Files:**
  - `docs/content/snippets/console-output/sui-help.mdx` (line 23)
  - `crates/sui/src/sui_commands.rs` (lines 432–433)
  - `docs/content/references/release-notes.mdx` (lines 363–370)
- **What’s wrong:** `sui completion` is a real top-level command and even has release-note examples, but there is still no corresponding page under `docs/content/references/cli/`.
- **What it should say:** Add a short CLI reference page with supported shells and output-file examples.
- **Impact:** Users only discover the feature through `--help` or old release notes.

### 9. `fire-drill` still has no docs page or “internal-only” note
- **Category:** CLI commands & flags
- **Files:**
  - `docs/content/snippets/console-output/sui-help.mdx` (line 20)
  - `crates/sui/src/sui_commands.rs` (line 392)
- **What’s wrong:** `sui --help` still exposes `fire-drill`, but the docs tree has no corresponding page and no note explaining whether it is internal/operator-only.
- **What it should say:** Either document it briefly or explicitly hide / annotate it as an internal tool.
- **Impact:** Low, but it still makes the public CLI surface look partially undocumented.

### 10. `MystenLabs` GitHub URL casing is still inconsistent in multiple docs
- **Category:** Content quality / canonical URLs
- **Files:**
  - `docs/content/onchain-finance/examples-patterns/loyalty-tokens.mdx:33`
  - `docs/content/snippets/quick-install.mdx:12`
  - `docs/content/getting-started/onboarding/sui-install.mdx:58`
  - `docs/content/sui-stack/walrus/sui-stack-walrus-sites.mdx:21,114`
- **What’s wrong:** These pages still use `mystenLabs` or `Mystenlabs` instead of `MystenLabs` in GitHub URLs.
- **What it should say:** Normalize all GitHub and raw GitHub URLs to canonical `MystenLabs` casing.
- **Impact:** Low. The URLs currently resolve, but the inconsistency is sloppy and previously fixed only in some pages.

---

## Notes

### What improved since last audit
- The main zkLogin integration guide now defaults to Testnet instead of Devnet.
- Gasless stablecoin docs now explain that eligibility is governed by protocol config rather than a merged PR.
- `references/cli.mdx` now lists `sui external-keys`.
- DeepBook Predict contract docs now expose the public server URL and a curl example.
- `references/sui-move.mdx` now documents how `move-summary` content should be regenerated.

### Systemic patterns worth addressing
1. **Docs often improve in one page but not its neighbors.** zkLogin fixed the main page but not the demo; exchange integration fixed the active page but left a stale duplicate.
2. **Operator config docs need source-of-truth generation.** The `RpcConfig` drift is exactly the kind of thing that should be generated from the config schema, not maintained manually.
3. **CLI reference coverage still lags behind shipped commands.** A release checklist should require docs/examples for all commands present in `sui --help` and `sui client --help`.
4. **Freshness markers need enforcement.** `last_verified` only helps if stale dates are treated as failures, not decorations.

### Recommended follow-up order
1. Fix the full-node JSON-RPC wording bug.
2. Fill the missing `client.mdx` examples.
3. Switch the zkLogin demo to Testnet.
4. Remove or redirect the stale duplicate exchange guide.
5. Add `completion` docs and decide whether `fire-drill` should be publicly documented.
6. Re-verify DeepBook Predict content with the owning team.
