use serde::Serialize;
use std::{process::Stdio, time::Duration};
use tokio::process::Command;
use tokio::time::timeout;

use crate::{display, streaming};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CompatibilityCheck {
    pub session_type: String,
    pub desktop: String,
    pub backend: String,
    pub can_create_virtual_display: bool,
    pub capture_available: bool,
    pub h264_available: bool,
    pub vp8_available: bool,
    pub missing_tools: Vec<String>,
    pub warnings: Vec<String>,
    pub fallback_guidance: Vec<String>,
}

pub async fn run_compatibility_check() -> Result<CompatibilityCheck, String> {
    let session_type = std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "unknown".to_string());
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "unknown".to_string());
    let display_capability = display::detect_display_capability().await;
    let (h264_available, vp8_available, mjpeg_available) = streaming::gst_capabilities().await;

    let mut missing_tools = Vec::new();
    for tool in ["gst-inspect-1.0", "gst-launch-1.0"] {
        if !command_exists(tool).await {
            missing_tools.push(tool.to_string());
        }
    }

    if session_type == "x11" {
        for tool in ["xrandr", "cvt"] {
            if !command_exists(tool).await {
                missing_tools.push(tool.to_string());
            }
        }
    }

    if session_type == "wayland" && !command_exists("gdbus").await {
        missing_tools.push("gdbus".to_string());
    }

    let mut warnings = display_capability.warnings;
    if !mjpeg_available {
        warnings.push(
            "GStreamer MJPEG elements are missing, so browser streaming cannot start.".to_string(),
        );
    }
    if !h264_available && !vp8_available {
        warnings.push("No supported GStreamer video encoder was found.".to_string());
    }

    Ok(CompatibilityCheck {
        session_type,
        desktop,
        backend: format!("{:?}", display_capability.backend),
        can_create_virtual_display: display_capability.can_create_virtual_display,
        capture_available: display_capability.capture_available && mjpeg_available,
        h264_available,
        vp8_available,
        missing_tools,
        warnings,
        fallback_guidance: display_capability.fallback_guidance,
    })
}

async fn command_exists(command: &str) -> bool {
    let mut check = Command::new("sh");
    check
        .arg("-c")
        .arg(format!("command -v {command} >/dev/null 2>&1"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    timeout(COMMAND_TIMEOUT, check.status())
        .await
        .ok()
        .and_then(Result::ok)
        .is_some_and(|status| status.success())
}
