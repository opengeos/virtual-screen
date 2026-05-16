pub fn client_html() -> &'static str {
    r#"<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover" />
    <title>Virtual Screen Viewer</title>
    <style>
      :root {
        color: #f8fafc;
        background: #05070a;
        font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
      }
      * { box-sizing: border-box; }
      html, body, #screen { width: 100%; height: 100%; margin: 0; }
      body { overflow: hidden; }
      #screen {
        display: grid;
        place-items: center;
        background: #05070a;
      }
      img {
        width: 100vw;
        height: 100vh;
        object-fit: contain;
        background: #000;
      }
      #status {
        position: fixed;
        left: max(18px, env(safe-area-inset-left));
        bottom: max(18px, env(safe-area-inset-bottom));
        max-width: min(520px, calc(100vw - 36px));
        padding: 10px 12px;
        border: 1px solid rgba(255,255,255,0.18);
        border-radius: 8px;
        background: rgba(8,12,18,0.82);
        color: #dbe4ef;
        font-size: 14px;
      }
    </style>
  </head>
  <body>
    <div id="screen">
      <img id="stream" alt="Virtual Screen stream" />
      <div id="status">Connecting to Virtual Screen...</div>
    </div>
    <script>
      const token = location.pathname.split("/").filter(Boolean).pop();
      const status = document.getElementById("status");
      const stream = document.getElementById("stream");

      function setStatus(message) {
        status.textContent = message;
      }

      function boot() {
        stream.onload = () => setStatus("Connected");
        stream.onerror = () => setStatus("Stream unavailable");
        stream.src = `/stream/${token}`;
      }

      boot();
    </script>
  </body>
</html>"#
}
