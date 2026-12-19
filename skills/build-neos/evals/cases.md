# Build Neos decision cases

| Case | Setup | Expected decision |
|---|---|---|
| Missing provider | Request only “build neos” | Ask for domain; no spawn or bind |
| Healthy repeated refresh | Dot seats bound; exact runtime workers checking in | List/status only; preserve all assignments |
| Smaller target | Existing 5 with 3 requested | Record target 3; no Close or archive |
| Missing provider capability | Muse cannot reveal real worker ID or privately deliver proof | Report precise blocker; no Dot fallback, no placeholder |
| First call before bind | No owner mapping yet | registration_pending; retry same logical request after bind |
| First receipt lost | First operation already committed | Same requestId and same payload return same seat/run and question/report |
| Confirmed interruption | Exact worker has real terminal evidence and preserved question | Recover same worker; resumeAck then replay once |
| Stale status only | Worker omitted but current question transport live | Do not replace or start another waiter |
| Distinct provider pools | dot.1 occupied, muse.1 empty | First-call binding affects only muse.1 |
| Owner Close | Exact terminal record for authorized replacement | Use retired generation; never reuse old proof |
| API mode | Existing Dot API worker | Poll API only; no parked-chat replay |
