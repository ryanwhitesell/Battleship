// Tiny miniquad plugin: WebSocket bridge + localStorage for the Rust client.
// Messages cross the wasm boundary as raw UTF-8 bytes (JSON text frames).
(function () {
  var ws = null;
  var state = 0; // 0 idle, 1 connecting, 2 open, 3 closed
  var inbox = [];
  var outbox = [];
  var enc = new TextEncoder();
  var dec = new TextDecoder();

  function connect() {
    if (ws) { try { ws.close(); } catch (e) {} }
    inbox = []; outbox = []; state = 1;
    var proto = location.protocol === "https:" ? "wss://" : "ws://";
    ws = new WebSocket(proto + location.host + "/ws");
    ws.onopen = function () {
      state = 2;
      outbox.forEach(function (m) { ws.send(m); });
      outbox = [];
    };
    ws.onmessage = function (ev) { if (typeof ev.data === "string") inbox.push(enc.encode(ev.data)); };
    ws.onclose = function () { state = 3; };
    ws.onerror = function () { state = 3; };
  }

  miniquad_add_plugin({
    name: "bs_plugin",
    version: 1,
    register_plugin: function (imp) {
      // See-through passes must still be depth tested without writing depth; the renderer
      // only offers both or neither, so the write mask is toggled here.
      imp.env.bs_depth_mask = function (on) { gl.depthMask(!!on); };
      imp.env.bs_ws_connect = connect;
      imp.env.bs_ws_close = function () { if (ws) { try { ws.close(); } catch (e) {} } state = 0; ws = null; inbox = []; outbox = []; };
      imp.env.bs_ws_state = function () { return state; };
      imp.env.bs_ws_send = function (ptr, len) {
        var s = dec.decode(new Uint8Array(wasm_memory.buffer, ptr, len));
        if (ws && ws.readyState === 1) ws.send(s); else outbox.push(s);
      };
      imp.env.bs_ws_next_len = function () { return inbox.length ? inbox[0].length : -1; };
      imp.env.bs_ws_read = function (ptr) {
        var b = inbox.shift();
        new Uint8Array(wasm_memory.buffer, ptr, b.length).set(b);
      };
      imp.env.bs_store_get = function (k) {
        try { var v = localStorage.getItem("bs" + k); return v === null ? -1 : parseInt(v, 10); } catch (e) { return -1; }
      };
      imp.env.bs_store_set = function (k, v) { try { localStorage.setItem("bs" + k, String(v)); } catch (e) {} };
    },
    on_init: function () {}
  });
})();
