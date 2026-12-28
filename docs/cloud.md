# SynapBuddy cloud protocol v1

The service is optional. Local editing, CLI, MCP, themes and exports have no dependency on it. The default development endpoint is `http://localhost:47831`. Use HTTPS and WSS off loopback. Never put credentials into URLs, Markdown or the workspace manifest.

## Sign-in and workspace selection

Open `/auth` in the system browser and use Clerk to authorize a device. Exchange the code via `POST /auth/redeem` with a JSON object containing `token`. The response contains a device `token`. Codes expire after three minutes and are single-use. Device sessions expire after 30 days. Use `POST /auth/logout` with that device token in the same JSON format to revoke it. An offline sign-out removes local credentials but cannot guarantee server revocation.

Send `Authorization: Bearer <device token>` on HTTP API calls. Requests and responses use JSON except for asset bytes.

| Route | Behavior |
| --- | --- |
| GET /v1/workspaces | List id, name, personal flag and role |
| POST /v1/workspaces | Create a shared workspace with a name |
| POST /v1/join | Accept a one-use invitation code |
| GET /v1/billing/status | Read subscription availability and entitlement |
| POST /v1/billing/checkout or /v1/billing/portal | Request a Stripe-hosted URL when configured |

The following routes are relative to `/v1/workspaces/{workspace UUID}`.

| Route | Behavior |
| --- | --- |
| POST /invites | Owner issues an editor or viewer code for a shared workspace |
| GET /members | List user IDs and roles |
| DELETE /members/{user} | Owner removes a member |
| GET /history | List version checkpoints |
| POST /history/{version} | Recover an independent copy |
| GET or POST /notes/{note}/comments | Read the latest comments or add a body |
| DELETE /notes/{note}/comments/{comment} | Author or owner removes a comment |
| POST /assets | Upload bytes, receive a digest |
| GET /assets/{digest} | Download an attachment |

## Live session

1. Open a WebSocket at `/v1/sync`. Send a JSON text frame containing `token` and `workspace` within ten seconds. An omitted workspace selects the personal one.
2. Expect a text frame with type `ready`, workspace UUID, role, version, user and connection. The next binary message is a complete Yrs v1 update, including on an empty workspace.
3. Merge local changes with the incoming snapshot. Send the resulting snapshot and then incremental binary updates. Each accepted update receives a text frame with type `ack` and version. Peer changes arrive as binary updates. Reconnect for a full snapshot on a gap. Keep local history until acknowledged.
4. Send cursor presence as JSON with note UUID, cursor and selection byte offsets. The server relays type `presence`, user, connection and data. A null data value indicates departure.

The current workspace snapshot limit is 8 MiB. Presence messages are limited to 4 KiB. File attachments travel separately. The app persists a [replica](sync.md) alongside each cached notebook and displays cloud status at the bottom of the window. An offline status can indicate an expired session or revoked access. Preserve unsynced work before signing in again. Access revocation prevents future synchronization and cannot erase earlier copies.

## Development limits

The client targets small workspaces and one browser tab per workspace. Keep regular independent backups. Device caches and server content are readable by anyone with corresponding filesystem or database access. This version offers no end-to-end encryption. The current service uses a single application process for live fan-out. Comments refresh every three seconds while open. Attachments, history, membership changes and comments require connectivity. The app supports editor invitations. The API also supports read-only viewers.
