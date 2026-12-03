# Battleship

Online, browser-hosted Battleship written in Rust. Server-authoritative, playable
on desktop and on tablets (touch-first UI), with animated bombs, red/white pegs,
selectable backgrounds, and three rulesets.

| Mode    | Rules |
|---------|-------|
| Classic | Alternating turns, one shot each. |
| Tactics | Alternating turns; spend your turn firing **or** moving/rotating one ship. Damage travels with the ship, old pegs stay on the water. |
| Chaos   | No turns. Each ship has its own cooldown and special weapon; bombs take 1.5 s to land, so you can **dodge** by moving a ship in flight. |

Chaos weapons: Destroyer = single shot (3 s), Submarine = torpedo pair (5 s), Cruiser = broadside of 3 (7 s),
Battleship = 2x2 barrage (10 s), Carrier = plus-shaped airstrike (14 s). Moving a ship has a 4 s cooldown.

## Run it

Needs Rust (stable) with the wasm target, once: `rustup target add wasm32-unknown-unknown`

```powershell
.\build-web.ps1                                  # builds the WASM client into ./web
cargo run -p battleship-server --release         # http://localhost:8080
```

`PORT` and `WEB_DIR` environment variables override the defaults (8080, `web`).
Test the rules engine (including bot-vs-bot games in every mode): `cargo test -p battleship-core`.

To play with someone: **Host a Room**, share the 4-letter code, they tap **Join a Room**.
Open the server's URL on a tablet on the same network (`http://<your-pc-ip>:8080`).

## Layout

```
crates/core    rules engine, wire protocol, match session, bot AI  (no I/O, unit-tested)
crates/server  axum: serves ./web, WebSocket rooms, 50 ms tick that resolves landed bombs
crates/client  macroquad client compiled to WASM (all art and audio is procedural)
web/           index.html, bs_plugin.js (WebSocket + localStorage bridge); the build adds the .wasm and JS bundle
```

Design notes: the server never sends enemy ship positions (only shot results; sunk ships and the final
reveal are the exceptions). Clients send intents (`Fire`, `Move`, `PlaceFleet`); the server validates every one and
resolves bombs against the fleet *as it stands at impact time*.

## Controls

Tap/click an enemy cell to aim (footprint of the selected ship's weapon is previewed), tap **FIRE!**.
Tap a fleet card (or your own ship) to select it; arrows/Rotate move it. Keyboard: Space fire, 1-5 select, arrows + R move.
Placement: tap a card then the board, drag to reposition, tap a placed ship to rotate it.

## Not done yet (honest list)

- Reconnect after a dropped connection (the room is freed when a player disconnects).
- Accounts, rankings, replays, spectators; Dockerfile / TLS setup for public hosting (put it behind a TLS reverse proxy; the client uses `wss://` automatically on https).
- Custom font (uses macroquad's built-in pixel font), PWA icons, WebGPU path.
- Only tested in the in-app browser (Chromium) at desktop and 768x1024 sizes; real iPad Safari / Android testing is still needed, especially audio unlock and touch feel.
