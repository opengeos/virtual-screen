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
        width: 16px;
        height: 16px;
        right: max(6px, env(safe-area-inset-right));
        top: max(6px, env(safe-area-inset-top));
        opacity: 0.02;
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
      <video id="keepalive" playsinline></video>
    </div>
    <script>
      const pathParts = location.pathname.split("/").filter(Boolean);
      const token = pathParts[0] === "client" && pathParts.length > 1 ? pathParts[1] : "";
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
      let accessPollTimer = 0;
      let streamStarted = false;
      const keepaliveVideo =
        "data:video/mp4;base64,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";

      function setStatus(message) {
        status.textContent = message;
        showControls();
      }

      function viewerId() {
        const key = "virtual-screen-viewer-id";
        const existing = window.localStorage.getItem(key);
        if (existing) {
          return existing;
        }

        const next =
          window.crypto && window.crypto.randomUUID
            ? window.crypto.randomUUID()
            : `${Date.now()}-${Math.random().toString(36).slice(2)}`;
        window.localStorage.setItem(key, next);
        return next;
      }

      async function requestAccess(id) {
        const response = await fetch("/viewer/request", {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
          },
          body: JSON.stringify({
            viewerId: id,
            userAgent: navigator.userAgent,
          }),
        });

        if (!response.ok) {
          throw new Error("Session unavailable");
        }

        return response.json();
      }

      async function checkAccess(id) {
        const response = await fetch(`/viewer/${encodeURIComponent(id)}/status`, {
          cache: "no-store",
        });

        if (!response.ok) {
          throw new Error("Session unavailable");
        }

        return response.json();
      }

      function streamUrl(id) {
        const query = `viewerId=${encodeURIComponent(id)}`;
        return token ? `/stream/${encodeURIComponent(token)}?${query}` : `/stream?${query}`;
      }

      function startStream(id) {
        if (streamStarted) {
          return;
        }
        streamStarted = true;
        window.clearInterval(accessPollTimer);
        stream.onload = () => setStatus("Connected");
        stream.onerror = () => setStatus("Stream unavailable");
        stream.src = streamUrl(id);
      }

      function applyAccessStatus(id, request) {
        if (request.status === "approved") {
          setStatus("Approved. Connecting...");
          startStream(id);
          return;
        }

        if (request.status === "denied") {
          window.clearInterval(accessPollTimer);
          setStatus("Connection denied by host.");
          return;
        }

        setStatus("Waiting for host approval...");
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
        if (!keepAwakeEnabled) {
          await enableKeepAwake();
        }

        const candidates = [document.documentElement, document.body, screen];
        const target = candidates.find((element) => {
          return element.requestFullscreen || element.webkitRequestFullscreen;
        });
        const request = target && (target.requestFullscreen || target.webkitRequestFullscreen);

        if (!request) {
          setStatus("This browser may require installing the page as an app for fullscreen.");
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
        keepalive.srcObject = null;
        keepalive.src = keepaliveVideo;
        keepalive.muted = false;
        keepalive.loop = false;
        keepalive.volume = 1;
        keepalive.playsInline = true;
        keepalive.setAttribute("playsinline", "");
        keepalive.setAttribute("webkit-playsinline", "");
        keepalive.addEventListener("timeupdate", nudgeKeepaliveVideo);
        await keepalive.play();
        window.clearInterval(fallbackTimer);
        fallbackTimer = window.setInterval(() => {
          if (keepAwakeEnabled && keepalive.paused) {
            keepalive.play().catch(() => {});
          }
        }, 15000);
        updateAwakeButton(true);
        setStatus("Keep awake enabled");
        return true;
      }

      function nudgeKeepaliveVideo() {
        if (keepalive.duration > 1 && keepalive.currentTime > 0.5) {
          keepalive.currentTime = Math.random() * 0.5;
        }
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
        keepalive.pause();
        keepalive.removeEventListener("timeupdate", nudgeKeepaliveVideo);
        keepalive.removeAttribute("src");
        keepalive.load();
        updateAwakeButton(false);
        setStatus("Keep awake disabled");
      }

      async function boot() {
        const id = viewerId();
        try {
          const initialRequest = await requestAccess(id);
          applyAccessStatus(id, initialRequest);
          if (streamStarted || initialRequest.status === "denied") {
            return;
          }
          accessPollTimer = window.setInterval(async () => {
            try {
              applyAccessStatus(id, await checkAccess(id));
            } catch (error) {
              window.clearInterval(accessPollTimer);
              setStatus("Session unavailable");
            }
          }, 1200);
        } catch (error) {
          setStatus("Session unavailable");
        }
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
