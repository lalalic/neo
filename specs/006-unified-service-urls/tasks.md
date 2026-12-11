# Implementation Tasks — Unified Service URLs
Each checkbox requires code/tests *and* live evidence. Use no permanent legacy path.

- [x] T01 [P1] Discover repos, current URLs, auth boundaries, and production Workers.
- [x] T02 [P1] Author canonical design contract and detailed spec/plan; link global AGENTS.md.
- [x] T03 [P1] Add website/private-host isolation tests; implement edge route split.
- [x] T04 [P1] Add commerce path adapter tests including Stripe webhook, image URL and assets.
- [x] T05 [P1] Implement Commerce Cloud Worker path + production route and verify API health/catalog/signatures.
- [x] T06 [P1] Update all WebHelm clients + signed official bundle, test and deploy to all three nodes.
- [x] T07 [P1] Reconfigure Stripe webhook to canonical path; verify signed delivery without real charges.
- [x] T08 [P1] Provision my.neo.qili2.com DNS/TLS and native personal host; verify unauthorized and OAuth flow.
- [ ] T09 [P1] Update Neo client, bootstrap and mobile; exercise real MCP tools/list and connectivity.
- [ ] T10 [P2] Add Entitlement route and consumers, verify Stripe read-only response.
- [x] T11 [P1] Validate model/neo-setup endpoints regression, security audits and direct cutover no legacy.
- [ ] T12 [P1] Review all diffs, merge tested changes, verify live outcomes and clean worktrees.

Detailed readbacks, limitations and pending final release gates are in [verification.md](verification.md).
