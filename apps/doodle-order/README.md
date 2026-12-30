# 画画订单 (Doodle Order)

Drawing orders run as series. The owner sends an order, the artist sees what to
finish and hands in, and each order becomes two videos.

| Folder | Contents |
| --- | --- |
| `web/owner/` | To-do, series, videos, browser jobs, the artist's link |
| `web/guest/` | The artist's page: steps, files, publish yes or no, hand in |
| `server/orders.mjs` | Series, orders, the artist's choices |
| `server/videos.mjs`, `browser.mjs` | Review; YouTube jobs through WebHelm |
| `server/media.mjs`, `db.mjs` | Files; saved state |
| `server/api.mjs`, `http.mjs` | What each side may see and do; loopback HTTP |

Rules the code enforces:

- The artist never receives owner notes, drafts, videos or channel numbers.
- Upload needs the artist's yes, accepted art, an approved video, the channel ID
  and a confirmation. It is always PRIVATE. An uncertain result is never retried.
- WebHelm's YouTube Action has no schedule or AI-label field yet, so the owner
  sets both in YouTube Studio.

Test with `npm test`. Install with `neo app install doodle-order --apply`.
