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
      video {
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
      <video id="video" autoplay playsinline muted></video>
      <div id="status">Connecting to Virtual Screen...</div>
    </div>
    <script>
      const token = location.pathname.split("/").filter(Boolean).pop();
      const wsUrl = `${location.protocol === "https:" ? "wss" : "ws"}://${location.host}/signal/${token}`;
      const status = document.getElementById("status");
      const video = document.getElementById("video");
      let pc;

      function setStatus(message) {
        status.textContent = message;
      }

      function send(socket, message) {
        socket.send(JSON.stringify(message));
      }

      async function boot() {
        const socket = new WebSocket(wsUrl);
        pc = new RTCPeerConnection({ iceServers: [] });
        pc.addTransceiver("video", { direction: "recvonly" });

        pc.ontrack = (event) => {
          video.srcObject = event.streams[0];
          setStatus("Connected");
        };
        pc.onconnectionstatechange = () => {
          setStatus(`WebRTC ${pc.connectionState}`);
        };
        pc.onicecandidate = (event) => {
          if (event.candidate) {
            send(socket, { type: "ice-candidate", candidate: event.candidate });
          }
        };

        socket.onopen = async () => {
          setStatus("Paired. Waiting for host media.");
          send(socket, { type: "viewer-ready", userAgent: navigator.userAgent });
          const offer = await pc.createOffer();
          await pc.setLocalDescription(offer);
          send(socket, { type: "offer", sdp: offer.sdp });
        };

        socket.onmessage = async (event) => {
          const message = JSON.parse(event.data);
          if (message.type === "answer") {
            await pc.setRemoteDescription({ type: "answer", sdp: message.sdp });
          } else if (message.type === "ice-candidate") {
            await pc.addIceCandidate(message.candidate);
          } else if (message.type === "status") {
            setStatus(message.message);
          }
        };

        socket.onclose = () => setStatus("Disconnected from host");
        socket.onerror = () => setStatus("Connection error");
      }

      boot().catch((error) => setStatus(String(error)));
    </script>
  </body>
</html>"#
}
