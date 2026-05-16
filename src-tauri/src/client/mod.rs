pub fn client_html() -> &'static str {
    r#"<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover" />
    <meta name="mobile-web-app-capable" content="yes" />
    <meta name="apple-mobile-web-app-capable" content="yes" />
    <meta name="apple-mobile-web-app-title" content="Virtual Screen" />
    <meta name="apple-mobile-web-app-status-bar-style" content="black-translucent" />
    <title>Virtual Screen Viewer</title>
    <style>
      :root {
        color: #f8fafc;
        background: #05070a;
        font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
      }
      * { box-sizing: border-box; }
      html, body, #screen { width: 100%; height: 100%; margin: 0; }
      body {
        overflow: hidden;
        overscroll-behavior: none;
        touch-action: manipulation;
        -webkit-user-select: none;
        user-select: none;
      }
      #screen {
        display: grid;
        place-items: center;
        background: #05070a;
        cursor: none;
      }
      img {
        width: 100vw;
        height: 100vh;
        object-fit: contain;
        background: #000;
      }
      #controls {
        position: fixed;
        left: max(14px, env(safe-area-inset-left));
        right: max(14px, env(safe-area-inset-right));
        bottom: max(14px, env(safe-area-inset-bottom));
        display: flex;
        align-items: center;
        gap: 8px;
        opacity: 1;
        transition: opacity 180ms ease;
      }
      #controls.hidden {
        opacity: 0;
        pointer-events: none;
      }
      button, #status {
        border: 1px solid rgba(255,255,255,0.18);
        border-radius: 8px;
        background: rgba(8,12,18,0.82);
        color: #dbe4ef;
        font-size: 14px;
      }
      button {
        min-width: 44px;
        min-height: 44px;
        padding: 0 12px;
        color: #fff;
      }
      button.active {
        border-color: rgba(125, 211, 252, 0.9);
        background: rgba(14, 116, 144, 0.86);
      }
      #status {
        min-height: 44px;
        display: flex;
        align-items: center;
        flex: 1;
        padding: 10px 12px;
      }
      #keepalive {
        position: fixed;
        width: 1px;
        height: 1px;
        left: -10px;
        bottom: -10px;
        opacity: 0;
        pointer-events: none;
      }
    </style>
  </head>
  <body>
    <div id="screen">
      <img id="stream" alt="Virtual Screen stream" />
      <div id="controls">
        <button id="fullscreen" type="button" title="Fullscreen" aria-label="Fullscreen">⛶</button>
        <button id="awake" type="button" title="Keep screen awake" aria-label="Keep screen awake">☀</button>
        <div id="status">Connecting to Virtual Screen...</div>
      </div>
      <video id="keepalive" muted playsinline loop></video>
    </div>
    <script>
      const token = location.pathname.split("/").filter(Boolean).pop();
      const status = document.getElementById("status");
      const stream = document.getElementById("stream");
      const screen = document.getElementById("screen");
      const controls = document.getElementById("controls");
      const fullscreenButton = document.getElementById("fullscreen");
      const awakeButton = document.getElementById("awake");
      const keepalive = document.getElementById("keepalive");
      let controlsTimer = 0;
      let keepAwakeEnabled = false;
      let wakeLock = null;
      let fallbackTimer = 0;
      let fallbackCanvas = null;

      function setStatus(message) {
        status.textContent = message;
        showControls();
      }

      function showControls() {
        controls.classList.remove("hidden");
        window.clearTimeout(controlsTimer);
        controlsTimer = window.setTimeout(() => {
          if (stream.complete && stream.naturalWidth > 0) {
            controls.classList.add("hidden");
          }
        }, 4200);
      }

      async function enterFullscreen() {
        const candidates = [document.documentElement, document.body, screen];
        const target = candidates.find((element) => {
          return element.requestFullscreen || element.webkitRequestFullscreen;
        });
        const request = target && (target.requestFullscreen || target.webkitRequestFullscreen);

        if (!request) {
          setStatus("iPadOS may require Add to Home Screen for fullscreen.");
          return;
        }

        try {
          await request.call(target);
          setStatus("Fullscreen enabled");
        } catch (error) {
          setStatus("Fullscreen blocked. Try Add to Home Screen.");
        }
      }

      function updateAwakeButton(active) {
        awakeButton.classList.toggle("active", active);
      }

      async function requestWakeLock() {
        if ("wakeLock" in navigator && window.isSecureContext) {
          wakeLock = await navigator.wakeLock.request("screen");
          wakeLock.addEventListener("release", () => {
            wakeLock = null;
            updateAwakeButton(false);
          });
          updateAwakeButton(true);
          setStatus("Keep awake enabled");
          return true;
        }
        return false;
      }

      async function startFallbackKeepAwake() {
        fallbackCanvas = fallbackCanvas || document.createElement("canvas");
        fallbackCanvas.width = 2;
        fallbackCanvas.height = 2;
        const context = fallbackCanvas.getContext("2d");
        if (!context || !fallbackCanvas.captureStream) {
          setStatus("Keep awake needs browser support or Auto-Lock set to Never.");
          return false;
        }

        const stream = fallbackCanvas.captureStream(1);
        keepalive.srcObject = stream;
        await keepalive.play();

        let toggle = false;
        const draw = () => {
          context.fillStyle = toggle ? "black" : "rgb(17,17,17)";
          context.fillRect(0, 0, 2, 2);
          toggle = !toggle;
        };
        draw();
        window.clearInterval(fallbackTimer);
        fallbackTimer = window.setInterval(draw, 15000);
        updateAwakeButton(true);
        setStatus("Keep awake fallback enabled");
        return true;
      }

      async function enableKeepAwake() {
        keepAwakeEnabled = true;
        try {
          if (await requestWakeLock()) {
            return;
          }
          await startFallbackKeepAwake();
        } catch (error) {
          keepAwakeEnabled = false;
          updateAwakeButton(false);
          setStatus("Keep awake was blocked by the browser.");
        }
      }

      async function disableKeepAwake() {
        keepAwakeEnabled = false;
        window.clearInterval(fallbackTimer);
        fallbackTimer = 0;
        if (wakeLock) {
          await wakeLock.release().catch(() => {});
          wakeLock = null;
        }
        if (keepalive.srcObject) {
          for (const track of keepalive.srcObject.getTracks()) {
            track.stop();
          }
          keepalive.srcObject = null;
        }
        updateAwakeButton(false);
        setStatus("Keep awake disabled");
      }

      function boot() {
        stream.onload = () => setStatus("Connected");
        stream.onerror = () => setStatus("Stream unavailable");
        stream.src = `/stream/${token}`;
      }

      fullscreenButton.addEventListener("click", enterFullscreen);
      awakeButton.addEventListener("click", () => {
        if (keepAwakeEnabled) {
          disableKeepAwake();
        } else {
          enableKeepAwake();
        }
      });
      screen.addEventListener("click", showControls);
      document.addEventListener("visibilitychange", () => {
        if (document.visibilityState === "visible" && keepAwakeEnabled && !wakeLock) {
          enableKeepAwake();
        }
      });

      boot();
    </script>
  </body>
</html>"#
}
