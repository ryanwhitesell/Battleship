# Battleship

Online, browser-hosted Battleship written in Rust. The server is authoritative, the client is a
macroquad app compiled to WASM with a 3D console-style board (or an open-sea view), and everything,
art and audio included, is generated procedurally. It plays on desktop and on tablets (touch-first UI).

*Battleship is a trademark of its owner. This is an independent, unaffiliated hobby project.*

## Game modes

| Mode    | Rules |
|---------|-------|
| Classic | Vanilla: alternating turns, one shot each, standard fleet on a 10x10 board. |
| Kids    | Smaller 8x8 board, small fleet (including a 1-square tug boat), forgiving rules. |
| Tactics | Alternating turns; spend your turn firing **or** moving/rotating one ship. Damage travels with the ship. |
| Chaos   | No turns. Ships fire on their own cooldowns with special weapons; bombs take time to land, so you can dodge by moving a ship in flight. |
| Custom  | You choose, see below. |

**Custom rooms** let the host toggle:

- turn-based or real-time play
- moving ships
- special weapons (each ship type has its own, with reload times)
- sonar pings (limited number, reveal ships in a small radius; handy when ships can move)
- board size from 8x8 to 16x16
- fleet by points: pick ships from the catalog within a budget, or randomize a fleet
- "hit again" (a hit earns another shot)

**Arena** (host only) puts 2 to 8 captains on ONE shared sea. Everyone's fleet sits on the same board, so a bomb can
hit anybody, friends included. The host picks:

- captains (max 2 to 8; the host can fill empty seats with bots) and optional teams (2 to 4; teammates see each other's ships)
- board size 8 to 16, turn-based (30 s per turn, then you lose it) or real time
- random deployment (the server scatters everyone) or each captain's own start zone
- queued shots (line up a shot while others take their turns), moving ships, special weapons, sonar, hit-again

Fleets shrink as the sea gets more crowded, so 8 captains on a 16x16 board get a smaller fleet than 2 on a 10x10.
The last captain (or team) afloat wins; sunk captains keep watching.

Ship catalog: Dreadnought (6), Carrier (5), Battleship (4), Cruiser (3), Submarine (3), Destroyer (2),
Patrol Boat (2), Tug Boat (1).

## Run it

Needs Rust (stable) with the wasm target, once: `rustup target add wasm32-unknown-unknown`

```powershell
.\build-web.ps1                                  # builds the WASM client into ./web
cargo run -p battleship-server --release         # http://localhost:8080
```

`PORT` and `WEB_DIR` environment variables override the defaults (8080, `web`).
Run the rules tests (including bot-vs-bot games): `cargo test -p battleship-core --release`.

To play with someone: **Host** a room (pick a mode and options) and share the 4-letter code, or let them
pick it from the server browser under **Join**. Open the server's URL on a tablet on the same network
(`http://<your-pc-ip>:8080`). For public hosting put the server behind a TLS reverse proxy; the client
uses `wss://` automatically on https.

## Layout

```
crates/core    rules engine, wire protocol, match session, bot AI  (no I/O, unit-tested)
crates/server  axum: serves ./web, WebSocket rooms, room list, 50 ms tick that resolves landed bombs
crates/client  macroquad client compiled to WASM (all art and audio is procedural)
web/           index.html, bs_plugin.js (WebSocket + localStorage bridge); the build adds the .wasm and JS bundle
```

Design notes: the server never sends enemy ship positions (only shot results, sonar contacts, and sunk
ships / the final reveal). Clients send intents (`Fire`, `Move`, `Ping`, `PlaceFleet`, ...); the server
validates every one, clamps client-sent rules (`RuleSet::sanitized`) and resolves bombs against the fleet
as it stands at impact time.

## Controls

- **Aim / fire:** click or tap an enemy cell to aim (the selected ship's weapon footprint is previewed), then **FIRE!**.
  While waiting, left-click queues a shot and right-click cancels it.
- **Ships:** tap a fleet card or your own ship to select it; arrows / Rotate move it when moving is on.
- **Ping:** use the PING button, then click the area to scan.
- **Camera:** drag to orbit; the +, - and RST buttons zoom and reset.
- **Placement:** tap a card then the board, drag to reposition, tap a placed ship to rotate it. Randomize is available.
- **Keyboard:** Space fire, 1-5 select, arrows + R move.

## Not done yet

- Reconnect after a dropped connection (the room is freed when a player disconnects).
- Accounts, rankings, replays, spectators; Dockerfile / TLS setup for public hosting.
- The console strip buttons only cover A-J / 1-10, so on larger boards use the board itself.
- The bot is simple.
- Mostly tested in the in-app browser (Chromium); real iPad Safari / Android testing, and audio quality on real speakers, still need checking.

## License

MIT, see [LICENSE](LICENSE).
