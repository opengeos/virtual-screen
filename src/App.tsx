import { useEffect, useMemo, useState } from "react";
import QRCode from "qrcode";
import {
  Activity,
  Check,
  CheckCircle2,
  MonitorUp,
  Play,
  RefreshCw,
  ShieldCheck,
  Square,
  Wifi,
  X,
} from "lucide-react";
import {
  CompatibilityCheck,
  FrameRate,
  NetworkInterface,
  ResolutionPreset,
  SessionInfo,
  ViewerRequest,
  approveViewer,
  denyViewer,
  listNetworkInterfaces,
  listViewerRequests,
  runCompatibilityCheck,
  startSession,
  stopSession,
} from "./tauri";
import { buildResolutionRequest, resolutionPresets } from "./presets";

const LOCALHOST_INTERFACE: NetworkInterface = {
  name: "localhost",
  address: "127.0.0.1",
  is_loopback: true,
};

function App() {
  const [interfaces, setInterfaces] = useState<NetworkInterface[]>([LOCALHOST_INTERFACE]);
  const [selectedInterface, setSelectedInterface] = useState<string>(LOCALHOST_INTERFACE.name);
  const [compatibility, setCompatibility] = useState<CompatibilityCheck | null>(null);
  const [session, setSession] = useState<SessionInfo | null>(null);
  const [qrDataUrl, setQrDataUrl] = useState<string>("");
  const [resolution, setResolution] = useState<ResolutionPreset>("720p");
  const [frameRate, setFrameRate] = useState<FrameRate>(15);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>("");
  const [viewerRequests, setViewerRequests] = useState<ViewerRequest[]>([]);

  const selectedAddress = useMemo(() => {
    return interfaces.find((item) => item.name === selectedInterface)?.address ?? "";
  }, [interfaces, selectedInterface]);

  const canStartSession = Boolean(selectedInterface) && Boolean(compatibility?.capture_available);
  const setupMessage = compatibility ? captureSetupMessage(compatibility) : "";

  async function refreshStatus() {
    setError("");
    const errors: string[] = [];

    const networkResult = await listNetworkInterfaces().catch((reason) => {
      errors.push(`Network check failed: ${String(reason)}`);
      return null;
    });

    if (networkResult) {
      applyNetworkInterfaces(networkResult);
      if (networkResult.length === 0) {
        errors.push("Network check returned no interfaces. Using localhost fallback.");
      }
    }

    const compatibilityResult = await runCompatibilityCheck().catch((reason) => {
      errors.push(`Compatibility check failed: ${String(reason)}`);
      return null;
    });

    if (compatibilityResult) {
      setCompatibility(compatibilityResult);
    } else {
      setCompatibility(null);
    }

    if (errors.length) {
      setError(errors.join(" | "));
    }
  }

  function applyNetworkInterfaces(nextInterfaces: NetworkInterface[]) {
    const usableInterfaces = nextInterfaces.length > 0 ? nextInterfaces : [LOCALHOST_INTERFACE];

    setInterfaces(usableInterfaces);
    setSelectedInterface((current) => {
      if (current && usableInterfaces.some((item) => item.name === current)) {
        return current;
      }
      const firstLan = usableInterfaces.find((item) => !item.is_loopback);
      return firstLan?.name ?? usableInterfaces[0].name;
    });
  }

  useEffect(() => {
    refreshStatus().catch((err) => setError(String(err)));
  }, []);

  useEffect(() => {
    if (!session) {
      setQrDataUrl("");
      return;
    }
    QRCode.toDataURL(session.url, {
      margin: 1,
      width: 220,
      color: {
        dark: "#111827",
        light: "#ffffff",
      },
    })
      .then(setQrDataUrl)
      .catch((err) => setError(String(err)));
  }, [session]);

  useEffect(() => {
    if (!session) {
      setViewerRequests([]);
      return;
    }

    let cancelled = false;

    async function refreshViewers() {
      try {
        const requests = await listViewerRequests();
        if (!cancelled) {
          setViewerRequests(requests);
        }
      } catch (err) {
        if (!cancelled) {
          setError(String(err));
        }
      }
    }

    refreshViewers();
    const interval = window.setInterval(refreshViewers, 1500);
    return () => {
      cancelled = true;
      window.clearInterval(interval);
    };
  }, [session]);

  async function handleStart() {
    setBusy(true);
    setError("");
    try {
      const nextSession = await startSession({
        interface_name: selectedInterface || null,
        codec: compatibility?.h264_available ? "h264" : "vp8",
        resolution: buildResolutionRequest(resolution, frameRate),
      });
      setSession(nextSession);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleStop() {
    setBusy(true);
    setError("");
    try {
      await stopSession();
      setSession(null);
      setViewerRequests([]);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleViewerDecision(viewerId: string, decision: "approve" | "deny") {
    setError("");
    try {
      if (decision === "approve") {
        await approveViewer(viewerId);
      } else {
        await denyViewer(viewerId);
      }
      setViewerRequests(await listViewerRequests());
    } catch (err) {
      setError(String(err));
    }
  }

  return (
    <main className="app-shell">
      <aside className="sidebar">
        <div className="brand">
          <MonitorUp size={28} />
          <div>
            <h1>Virtual Screen</h1>
            <p>KDE browser second screen</p>
          </div>
        </div>

        <section className="panel">
          <div className="panel-heading">
            <Wifi size={18} />
            <h2>Connection</h2>
          </div>
          <label>
            Network
            <select
              value={selectedInterface}
              onChange={(event) => setSelectedInterface(event.target.value)}
              disabled={Boolean(session)}
            >
              {interfaces.map((item) => (
                <option key={`${item.name}-${item.address}`} value={item.name}>
                  {item.name} · {item.address}
                </option>
              ))}
            </select>
          </label>
          <label>
            Resolution
            <select
              value={resolution}
              onChange={(event) => setResolution(event.target.value as ResolutionPreset)}
              disabled={Boolean(session)}
            >
              {Object.entries(resolutionPresets).map(([key, preset]) => (
                <option key={key} value={key}>
                  {preset.label}
                </option>
              ))}
            </select>
          </label>
          <label>
            Frame rate
            <select
              value={frameRate}
              onChange={(event) => setFrameRate(Number(event.target.value) as FrameRate)}
              disabled={Boolean(session)}
            >
              <option value={15}>15 fps</option>
              <option value={30}>30 fps</option>
              <option value={60}>60 fps</option>
            </select>
          </label>
        </section>

        <section className="panel">
          <div className="panel-heading">
            <Activity size={18} />
            <h2>Compatibility</h2>
          </div>
          <StatusRow label="Session" value={compatibility?.session_type ?? "Unknown"} />
          <StatusRow label="Desktop" value={compatibility?.desktop ?? "Unknown"} />
          <StatusRow label="Backend" value={compatibility?.backend ?? "Unknown"} />
          <StatusRow
            label="Capture"
            value={compatibility?.capture_available ? "Ready" : "Needs setup"}
          />
          <StatusRow
            label="Display target"
            value={compatibility?.can_create_virtual_display ? "Ready" : "Guided"}
          />
        </section>
      </aside>

      <section className="workspace">
        <header className="toolbar">
          <div>
            <p className="eyebrow">Host</p>
            <h2>{selectedAddress || "No network selected"}</h2>
          </div>
          <div className="actions">
            <button className="secondary" onClick={() => refreshStatus()} disabled={busy}>
              <RefreshCw size={16} />
              Refresh
            </button>
            {session ? (
              <button className="danger" onClick={handleStop} disabled={busy}>
                <Square size={16} />
                Stop
              </button>
            ) : (
              <button onClick={handleStart} disabled={busy || !canStartSession}>
                <Play size={16} />
                Start
              </button>
            )}
          </div>
        </header>

        {!session && selectedInterface && compatibility && !compatibility.capture_available ? (
          <div className="error">{setupMessage}</div>
        ) : null}

        {error ? <div className="error">{error}</div> : null}

        <div className="session-grid">
          <section className="pairing">
            <div>
              <p className="eyebrow">Client</p>
              <h2>{session ? "Scan to connect" : "Start a session"}</h2>
              <p>
                Open the link in any browser on the client device. The URL stays the same while
                the active session controls whether streaming is available.
              </p>
            </div>
            <div className="qr-frame">
              {qrDataUrl ? (
                <img src={qrDataUrl} alt="Pairing QR code" />
              ) : (
                <MonitorUp size={64} />
              )}
            </div>
            {session ? <code>{session.url}</code> : null}
          </section>

          <section className="readiness">
            <div className="panel-heading">
              <CheckCircle2 size={18} />
              <h2>Readiness</h2>
            </div>
            {session ? (
              <div className="viewer-requests">
                <div className="panel-heading compact">
                  <ShieldCheck size={18} />
                  <h3>Connection Requests</h3>
                </div>
                {viewerRequests.length ? (
                  <div className="viewer-list">
                    {viewerRequests.map((request) => (
                      <div className="viewer-row" key={request.viewer_id}>
                        <div>
                          <strong>{viewerLabel(request)}</strong>
                          <span>{request.user_agent}</span>
                        </div>
                        <div className="viewer-actions">
                          <span className={`status-pill ${request.status}`}>{request.status}</span>
                          {request.status === "pending" ? (
                            <>
                              <button
                                className="icon-button approve"
                                onClick={() => handleViewerDecision(request.viewer_id, "approve")}
                                title="Approve"
                                aria-label="Approve"
                              >
                                <Check size={16} />
                              </button>
                              <button
                                className="icon-button deny"
                                onClick={() => handleViewerDecision(request.viewer_id, "deny")}
                                title="Deny"
                                aria-label="Deny"
                              >
                                <X size={16} />
                              </button>
                            </>
                          ) : null}
                        </div>
                      </div>
                    ))}
                  </div>
                ) : (
                  <p className="empty-state">No viewer requests yet.</p>
                )}
              </div>
            ) : null}
            {compatibility?.warnings.map((warning) => (
              <p className="warning" key={warning}>
                {warning}
              </p>
            ))}
            {compatibility?.missing_tools.length ? (
              <div>
                <h3>Missing tools</h3>
                <ul>
                  {compatibility.missing_tools.map((tool) => (
                    <li key={tool}>{tool}</li>
                  ))}
                </ul>
              </div>
            ) : null}
            <div>
              <h3>Fallback setup</h3>
              <ul>
                {(compatibility?.fallback_guidance ?? []).map((item) => (
                  <li key={item}>{item}</li>
                ))}
              </ul>
            </div>
          </section>
        </div>
      </section>
    </main>
  );
}

function viewerLabel(request: ViewerRequest) {
  const requestedAt = new Date(Number(request.requested_at_epoch_ms));
  return `Viewer ${request.viewer_id.slice(0, 8)} · ${requestedAt.toLocaleTimeString()}`;
}

function StatusRow({ label, value }: { label: string; value: string }) {
  return (
    <div className="status-row">
      <span>{label}</span>
      <strong>{value}</strong>
    </div>
  );
}

function captureSetupMessage(compatibility: CompatibilityCheck) {
  if (compatibility.missing_tools.length > 0) {
    return "Capture is not ready yet. Install the missing tools listed in Readiness, then click Refresh.";
  }

  if (!compatibility.can_create_virtual_display) {
    return "Capture is not ready yet. Connect a headless HDMI dongle, configure a renderable XRandR VIRTUAL output, then click Refresh.";
  }

  return "Capture is not ready yet. Review the Readiness guidance, then click Refresh.";
}

export default App;
