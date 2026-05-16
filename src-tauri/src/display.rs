use serde::{Deserialize, Serialize};
use std::{
    process::{Output, Stdio},
    time::Duration,
};
use tokio::process::Command;
use tokio::time::timeout;

const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);
const IPAD_MONITOR_NAME: &str = "VirtualScreen-iPad";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VirtualDisplayRequest {
    pub width: u32,
    pub height: u32,
    pub refresh_rate: u32,
    pub position: DisplayPosition,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DisplayPosition {
    Right,
    Left,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CaptureSource {
    PipeWireNode {
        node_id: u32,
    },
    X11Output {
        name: String,
    },
    X11Rectangle {
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        framebuffer_width: u32,
        framebuffer_height: u32,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DisplayBackend {
    KdeWayland,
    KdeX11,
    Unsupported,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DisplayCapability {
    pub backend: DisplayBackend,
    pub can_create_virtual_display: bool,
    pub capture_available: bool,
    pub warnings: Vec<String>,
    pub fallback_guidance: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedCaptureSource {
    pub source: CaptureSource,
    pub cleanup: Option<CaptureCleanup>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureCleanup {
    XrandrMonitor {
        name: String,
        framebuffer_width: u32,
        framebuffer_height: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XrandrOutput {
    pub name: String,
    pub connected: bool,
    pub primary: bool,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub x: Option<i32>,
    pub y: Option<i32>,
}

impl XrandrOutput {
    pub fn is_known_virtual(&self) -> bool {
        self.name.starts_with("VIRTUAL") || self.name.starts_with("Virtual")
    }
}

pub async fn detect_display_capability() -> DisplayCapability {
    let session_type = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let is_kde = desktop.to_lowercase().contains("kde");

    if is_kde && session_type == "wayland" {
        let supports_virtual = portal_supports_virtual_source().await.unwrap_or(false);
        return DisplayCapability {
            backend: DisplayBackend::KdeWayland,
            can_create_virtual_display: supports_virtual,
            capture_available: command_exists("qdbus6").await || command_exists("dbus-send").await,
            warnings: if supports_virtual {
                Vec::new()
            } else {
                vec!["KDE Wayland was detected, but the ScreenCast portal did not advertise virtual monitor support.".to_string()]
            },
            fallback_guidance: fallback_guidance(),
        };
    }

    if is_kde && session_type == "x11" {
        let outputs = xrandr_outputs().await.unwrap_or_default();
        let has_virtual_output = outputs.iter().any(XrandrOutput::is_known_virtual);
        let has_monitor_objects = xrandr_monitor_objects_available().await;
        let has_extension_target = has_virtual_output || has_monitor_objects;
        let capture_ready = has_extension_target
            && command_exists("xrandr").await
            && gst_element_exists("ximagesrc").await;

        return DisplayCapability {
            backend: DisplayBackend::KdeX11,
            can_create_virtual_display: has_extension_target,
            capture_available: capture_ready,
            warnings: if has_extension_target {
                Vec::new()
            } else {
                vec![
                    "KDE X11 was detected, but XRandR cannot create a virtual monitor for extension."
                        .to_string(),
                ]
            },
            fallback_guidance: fallback_guidance(),
        };
    }

    DisplayCapability {
        backend: DisplayBackend::Unsupported,
        can_create_virtual_display: false,
        capture_available: false,
        warnings: vec!["Virtual Screen MVP currently targets KDE on X11 or Wayland.".to_string()],
        fallback_guidance: fallback_guidance(),
    }
}

pub async fn prepare_capture_source(
    request: &VirtualDisplayRequest,
) -> Result<PreparedCaptureSource, String> {
    match std::env::var("XDG_SESSION_TYPE").as_deref() {
        Ok("x11") => prepare_x11_capture_source(request).await,
        Ok("wayland") => Err(
            "Wayland virtual display setup is not implemented yet. Use KDE's ScreenCast portal setup guidance."
                .to_string(),
        ),
        _ => Err("Virtual Screen needs a KDE X11 or KDE Wayland session.".to_string()),
    }
}

async fn prepare_x11_capture_source(
    request: &VirtualDisplayRequest,
) -> Result<PreparedCaptureSource, String> {
    let outputs = xrandr_outputs().await?;
    let screen_size = xrandr_screen_size().await?;

    if let Some(virtual_output) = outputs.iter().find(|output| output.is_known_virtual()) {
        let output_name = virtual_output.name.clone();
        if !virtual_output.connected {
            let anchor = outputs
                .iter()
                .find(|output| output.connected && output.primary)
                .or_else(|| outputs.iter().find(|output| output.connected))
                .ok_or_else(|| {
                    "No connected XRandR output is available to anchor the iPad display."
                        .to_string()
                })?;
            configure_virtual_output(&output_name, &anchor.name, request).await?;
        }

        let outputs = xrandr_outputs().await?;
        let output = outputs
            .iter()
            .find(|output| output.name == output_name && output.connected)
            .ok_or_else(|| format!("XRandR output {output_name} did not become connected."))?;

        return Ok(PreparedCaptureSource {
            source: xrandr_output_capture_source(output, screen_size)?,
            cleanup: None,
        });
    }

    if xrandr_monitor_objects_available().await {
        return prepare_xrandr_monitor_capture_source(request, &outputs, screen_size).await;
    }

    Err(
        "XRandR cannot create a virtual monitor. Use KDE Wayland virtual monitor support or configure an X11 virtual output."
            .to_string(),
    )
}

async fn prepare_xrandr_monitor_capture_source(
    request: &VirtualDisplayRequest,
    outputs: &[XrandrOutput],
    screen_size: (u32, u32),
) -> Result<PreparedCaptureSource, String> {
    if request.position != DisplayPosition::Right {
        return Err("XRandR monitor setup currently supports right-side placement.".to_string());
    }

    let (x, y, width, height) = right_side_monitor_geometry(outputs, request)?;
    let framebuffer_width = (x as u32)
        .checked_add(width)
        .ok_or_else(|| "Virtual monitor framebuffer width overflowed.".to_string())?;
    let framebuffer_height = screen_size.1.max(height);

    let _ = run_xrandr(vec![
        "--delmonitor".to_string(),
        IPAD_MONITOR_NAME.to_string(),
    ])
    .await;
    run_xrandr(vec![
        "--fb".to_string(),
        format!("{framebuffer_width}x{framebuffer_height}"),
    ])
    .await?;
    run_xrandr(vec![
        "--setmonitor".to_string(),
        IPAD_MONITOR_NAME.to_string(),
        monitor_geometry_arg(width, height, x, y),
        "none".to_string(),
    ])
    .await?;

    Ok(PreparedCaptureSource {
        source: CaptureSource::X11Rectangle {
            x,
            y,
            width,
            height,
            framebuffer_width,
            framebuffer_height,
        },
        cleanup: Some(CaptureCleanup::XrandrMonitor {
            name: IPAD_MONITOR_NAME.to_string(),
            framebuffer_width: screen_size.0,
            framebuffer_height: screen_size.1,
        }),
    })
}

pub async fn cleanup_capture_source(cleanup: Option<&CaptureCleanup>) {
    let Some(cleanup) = cleanup else {
        return;
    };

    match cleanup {
        CaptureCleanup::XrandrMonitor {
            name,
            framebuffer_width,
            framebuffer_height,
        } => {
            let _ = run_xrandr(vec!["--delmonitor".to_string(), name.clone()]).await;
            let _ = run_xrandr(vec![
                "--fb".to_string(),
                format!("{framebuffer_width}x{framebuffer_height}"),
            ])
            .await;
        }
    }
}

fn right_side_monitor_geometry(
    outputs: &[XrandrOutput],
    request: &VirtualDisplayRequest,
) -> Result<(i32, i32, u32, u32), String> {
    let connected = outputs
        .iter()
        .filter(|output| output.connected)
        .collect::<Vec<_>>();
    if connected.is_empty() {
        return Err(
            "No connected XRandR output is available to anchor the iPad display.".to_string(),
        );
    }

    let right_edge = connected
        .iter()
        .filter_map(|output| Some(output.x? + output.width? as i32))
        .max()
        .ok_or_else(|| "Connected XRandR outputs have no active geometry.".to_string())?;

    Ok((right_edge, 0, request.width, request.height))
}

fn monitor_geometry_arg(width: u32, height: u32, x: i32, y: i32) -> String {
    let width_mm = pixels_to_mm(width);
    let height_mm = pixels_to_mm(height);
    format!("{width}/{width_mm}x{height}/{height_mm}+{x}+{y}")
}

fn pixels_to_mm(pixels: u32) -> u32 {
    ((pixels as f64 / 264.0) * 25.4).round().max(1.0) as u32
}

async fn xrandr_monitor_objects_available() -> bool {
    let mut command = Command::new("xrandr");
    command.arg("--listmonitors");
    command_output(command, "xrandr")
        .await
        .map(|output| output.status.success())
        .unwrap_or(false)
}

async fn xrandr_screen_size() -> Result<(u32, u32), String> {
    let mut command = Command::new("xrandr");
    command.arg("--query");
    let output = command_output(command, "xrandr").await?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).to_string());
    }

    parse_screen_size(&String::from_utf8_lossy(&output.stdout))
        .ok_or_else(|| "Failed to parse current XRandR screen size.".to_string())
}

fn parse_screen_size(input: &str) -> Option<(u32, u32)> {
    let line = input.lines().find(|line| line.starts_with("Screen "))?;
    let mut parts = line.split_whitespace();
    while let Some(part) = parts.next() {
        if part == "current" {
            let width = parts.next()?.trim_end_matches(',').parse().ok()?;
            parts.next()?;
            let height = parts.next()?.trim_end_matches(',').parse().ok()?;
            return Some((width, height));
        }
    }
    None
}

fn xrandr_output_capture_source(
    output: &XrandrOutput,
    screen_size: (u32, u32),
) -> Result<CaptureSource, String> {
    let (Some(x), Some(y), Some(width), Some(height)) =
        (output.x, output.y, output.width, output.height)
    else {
        return Err(format!(
            "XRandR output {} has no active geometry.",
            output.name
        ));
    };

    Ok(CaptureSource::X11Rectangle {
        x,
        y,
        width,
        height,
        framebuffer_width: screen_size.0,
        framebuffer_height: screen_size.1,
    })
}

async fn configure_virtual_output(
    output_name: &str,
    anchor_name: &str,
    request: &VirtualDisplayRequest,
) -> Result<(), String> {
    let modeline = cvt_modeline(request).await?;
    let mut newmode_args = vec!["--newmode".to_string(), modeline.name.clone()];
    newmode_args.extend(modeline.args);
    let _ = run_xrandr(newmode_args).await;
    let _ = run_xrandr(vec![
        "--addmode".to_string(),
        output_name.to_string(),
        modeline.name.clone(),
    ])
    .await;

    let position_arg = match request.position {
        DisplayPosition::Right => "--right-of",
        DisplayPosition::Left => "--left-of",
    };
    run_xrandr(vec![
        "--output".to_string(),
        output_name.to_string(),
        "--mode".to_string(),
        modeline.name,
        position_arg.to_string(),
        anchor_name.to_string(),
    ])
    .await
}

struct Modeline {
    name: String,
    args: Vec<String>,
}

async fn cvt_modeline(request: &VirtualDisplayRequest) -> Result<Modeline, String> {
    let mut command = Command::new("cvt");
    command
        .arg(request.width.to_string())
        .arg(request.height.to_string())
        .arg(request.refresh_rate.to_string());
    let output = command_output(command, "cvt").await?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).to_string());
    }

    parse_cvt_modeline(&String::from_utf8_lossy(&output.stdout))
        .ok_or_else(|| "Failed to parse cvt modeline output.".to_string())
}

fn parse_cvt_modeline(output: &str) -> Option<Modeline> {
    let line = output
        .lines()
        .find(|line| line.trim_start().starts_with("Modeline "))?;
    let mut parts = line.split_whitespace();
    parts.next()?;
    let name = parts.next()?.trim_matches('"').to_string();
    let args = parts.map(ToString::to_string).collect::<Vec<_>>();
    if args.is_empty() {
        return None;
    }

    Some(Modeline { name, args })
}

async fn run_xrandr(args: Vec<String>) -> Result<(), String> {
    let mut command = Command::new("xrandr");
    command.args(args);
    let output = command_output(command, "xrandr").await?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).to_string())
    }
}

pub async fn xrandr_outputs() -> Result<Vec<XrandrOutput>, String> {
    let mut command = Command::new("xrandr");
    command.arg("--query");
    let output = command_output(command, "xrandr").await?;

    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).to_string());
    }

    Ok(parse_xrandr_outputs(&String::from_utf8_lossy(
        &output.stdout,
    )))
}

pub fn parse_xrandr_outputs(input: &str) -> Vec<XrandrOutput> {
    input
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let name = parts.next()?;
            let status = parts.next()?;
            if status != "connected" && status != "disconnected" {
                return None;
            }

            let mut output = XrandrOutput {
                name: name.to_string(),
                connected: status == "connected",
                primary: false,
                width: None,
                height: None,
                x: None,
                y: None,
            };

            for part in parts {
                if part == "primary" {
                    output.primary = true;
                    continue;
                }

                if let Some((width, height, x, y)) = parse_geometry(part) {
                    output.width = Some(width);
                    output.height = Some(height);
                    output.x = Some(x);
                    output.y = Some(y);
                }
            }

            Some(output)
        })
        .collect()
}

fn parse_geometry(value: &str) -> Option<(u32, u32, i32, i32)> {
    let mut sections = value.split(['x', '+']);
    let width = sections.next()?.parse().ok()?;
    let height = sections.next()?.parse().ok()?;
    let x = sections.next()?.parse().ok()?;
    let y = sections.next()?.parse().ok()?;
    Some((width, height, x, y))
}

async fn portal_supports_virtual_source() -> Result<bool, String> {
    let mut command = Command::new("gdbus");
    command.args([
        "call",
        "--session",
        "--dest",
        "org.freedesktop.portal.Desktop",
        "--object-path",
        "/org/freedesktop/portal/desktop",
        "--method",
        "org.freedesktop.DBus.Properties.Get",
        "org.freedesktop.portal.ScreenCast",
        "AvailableSourceTypes",
    ]);
    let output = command_output(command, "gdbus").await?;

    if !output.status.success() {
        return Ok(false);
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(stdout.contains("uint32 4")
        || stdout.contains("uint32 5")
        || stdout.contains("uint32 6")
        || stdout.contains("uint32 7"))
}

async fn command_exists(command: &str) -> bool {
    let mut check = Command::new("sh");
    check
        .arg("-c")
        .arg(format!("command -v {command} >/dev/null 2>&1"));
    quiet_status_success(check).await
}

async fn gst_element_exists(element: &str) -> bool {
    let mut command = Command::new("gst-inspect-1.0");
    command.arg("--exists").arg(element);
    quiet_status_success(command).await
}

async fn command_output(mut command: Command, label: &str) -> Result<Output, String> {
    command.kill_on_drop(true);
    timeout(COMMAND_TIMEOUT, command.output())
        .await
        .map_err(|_| format!("{label} timed out"))?
        .map_err(|err| format!("failed to run {label}: {err}"))
}

async fn quiet_status_success(mut command: Command) -> bool {
    command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    timeout(COMMAND_TIMEOUT, command.status())
        .await
        .ok()
        .and_then(Result::ok)
        .is_some_and(|status| status.success())
}

fn fallback_guidance() -> Vec<String> {
    vec![
        "Use KDE Wayland with a ScreenCast portal that exposes virtual monitor support."
            .to_string(),
        "On X11, use XRandR 1.5 monitor objects or configure a VIRTUAL output.".to_string(),
        "After setup, run the compatibility check again before starting a session.".to_string(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_xrandr_connected_output() {
        let outputs = parse_xrandr_outputs(
            "Screen 0: minimum 320 x 200, current 1920 x 1080, maximum 16384 x 16384\nHDMI-1 connected primary 1920x1080+0+0 normal\nVIRTUAL1 disconnected normal\n",
        );

        assert_eq!(outputs.len(), 2);
        assert_eq!(outputs[0].name, "HDMI-1");
        assert!(outputs[0].primary);
        assert_eq!(outputs[0].width, Some(1920));
        assert_eq!(outputs[0].height, Some(1080));
        assert_eq!(outputs[1].name, "VIRTUAL1");
        assert!(!outputs[1].connected);
    }

    #[test]
    fn parses_cvt_modeline() {
        let modeline = parse_cvt_modeline(
            "# 2384x1668 59.99 Hz (CVT)\nModeline \"2384x1668_60.00\"  335.00  2384 2560 2816 3248  1668 1671 1681 1720 -hsync +vsync\n",
        )
        .expect("modeline should parse");

        assert_eq!(modeline.name, "2384x1668_60.00");
        assert_eq!(modeline.args[0], "335.00");
        assert_eq!(modeline.args.last().map(String::as_str), Some("+vsync"));
    }

    #[test]
    fn builds_capture_source_from_xrandr_geometry() {
        let source = xrandr_output_capture_source(
            &XrandrOutput {
                name: "VIRTUAL1".to_string(),
                connected: true,
                primary: false,
                width: Some(2388),
                height: Some(1668),
                x: Some(1920),
                y: Some(0),
            },
            (4308, 1668),
        )
        .expect("active output should produce a capture source");

        assert_eq!(
            source,
            CaptureSource::X11Rectangle {
                x: 1920,
                y: 0,
                width: 2388,
                height: 1668,
                framebuffer_width: 4308,
                framebuffer_height: 1668,
            }
        );
    }
}
