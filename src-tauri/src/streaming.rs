use serde::{Deserialize, Serialize};
use std::{process::Stdio, time::Duration};
use tokio::process::Command;
use tokio::time::timeout;

use crate::display::{CaptureSource, VirtualDisplayRequest};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Codec {
    H264,
    Vp8,
}

impl Codec {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.to_lowercase().as_str() {
            "h264" => Ok(Self::H264),
            "vp8" => Ok(Self::Vp8),
            other => Err(format!("unsupported codec: {other}")),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::H264 => "h264",
            Self::Vp8 => "vp8",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StreamingPlan {
    pub codec: Codec,
    pub bitrate_kbps: u32,
    pub pipeline: String,
}

pub async fn gst_element_exists(element: &str) -> bool {
    let mut command = Command::new("gst-inspect-1.0");
    command.arg("--exists").arg(element);
    quiet_status_success(command).await
}

pub async fn gst_capabilities() -> (bool, bool, bool) {
    let h264 = gst_element_exists("x264enc").await || gst_element_exists("openh264enc").await;
    let vp8 = gst_element_exists("vp8enc").await;
    let mjpeg = mjpeg_available().await;
    (h264, vp8, mjpeg)
}

pub async fn mjpeg_available() -> bool {
    gst_element_exists("ximagesrc").await
        && gst_element_exists("jpegenc").await
        && gst_element_exists("multipartmux").await
        && gst_element_exists("fdsink").await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MjpegSettings {
    pub frame_rate: u32,
    pub jpeg_quality: u32,
}

pub fn mjpeg_settings(request: &VirtualDisplayRequest) -> MjpegSettings {
    let pixels = u64::from(request.width) * u64::from(request.height);
    let (frame_rate_cap, jpeg_quality) = if pixels >= 5_000_000 {
        (12, 38)
    } else if pixels >= 3_000_000 {
        (18, 42)
    } else if pixels >= 2_000_000 {
        (24, 50)
    } else {
        (30, 55)
    };

    MjpegSettings {
        frame_rate: request.refresh_rate.clamp(1, frame_rate_cap),
        jpeg_quality,
    }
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

pub fn plan_pipeline(
    source: &CaptureSource,
    request: &VirtualDisplayRequest,
    codec: Codec,
) -> StreamingPlan {
    let source_fragment = match source {
        CaptureSource::PipeWireNode { node_id } => format!("pipewiresrc path={node_id}"),
        CaptureSource::X11Output { name } => {
            format!("ximagesrc display-name=:0 xid-name={name} use-damage=0")
        }
        CaptureSource::X11Rectangle {
            x,
            y,
            width,
            height,
            framebuffer_width,
            framebuffer_height,
        } => {
            let (right, bottom) = crop_edges(
                *x,
                *y,
                *width,
                *height,
                *framebuffer_width,
                *framebuffer_height,
            );
            format!(
                "ximagesrc display-name=:0 use-damage=0 ! videocrop left={x} top={y} right={right} bottom={bottom}"
            )
        }
    };

    let caps = format!(
        "video/x-raw,width={},height={},framerate={}/1",
        request.width, request.height, request.refresh_rate
    );

    let (encoder, payloader, encoding) = match codec {
        Codec::H264 => (
            "x264enc tune=zerolatency speed-preset=veryfast key-int-max=60 bitrate=12000",
            "rtph264pay config-interval=1 pt=96",
            "H264",
        ),
        Codec::Vp8 => (
            "vp8enc deadline=1 target-bitrate=12000000 keyframe-max-dist=60",
            "rtpvp8pay pt=96",
            "VP8",
        ),
    };

    StreamingPlan {
        codec,
        bitrate_kbps: 12_000,
        pipeline: format!(
            "{source_fragment} ! videoconvert ! videoscale ! {caps} ! {encoder} ! {payloader} ! application/x-rtp,media=video,encoding-name={encoding},payload=96 ! webrtcbin name=sendrecv"
        ),
    }
}

pub fn mjpeg_pipeline(
    source: &CaptureSource,
    request: &VirtualDisplayRequest,
) -> Result<String, String> {
    let source_fragment = match source {
        CaptureSource::X11Rectangle {
            x,
            y,
            width,
            height,
            framebuffer_width,
            framebuffer_height,
        } => format!(
            "ximagesrc display-name=:0 use-damage=0 ! videocrop left={x} top={y} right={} bottom={}",
            crop_right(*x, *width, *framebuffer_width),
            crop_bottom(*y, *height, *framebuffer_height)
        ),
        CaptureSource::X11Output { name } => {
            format!("ximagesrc display-name=:0 xid-name={name} use-damage=0")
        }
        CaptureSource::PipeWireNode { .. } => {
            return Err(
                "MJPEG streaming is currently implemented for X11 capture only.".to_string(),
            )
        }
    };
    let settings = mjpeg_settings(request);

    Ok(format!(
        "{source_fragment} ! queue max-size-buffers=2 max-size-bytes=0 max-size-time=0 leaky=downstream ! videorate drop-only=true max-rate={} ! videoconvert ! videoscale ! video/x-raw,width={},height={},framerate={}/1 ! queue max-size-buffers=1 max-size-bytes=0 max-size-time=0 leaky=downstream ! jpegenc idct-method=ifast quality={} ! multipartmux boundary=frame ! fdsink fd=1 sync=false async=false",
        settings.frame_rate,
        request.width,
        request.height,
        settings.frame_rate,
        settings.jpeg_quality
    ))
}

fn crop_edges(
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    framebuffer_width: u32,
    framebuffer_height: u32,
) -> (u32, u32) {
    (
        crop_right(x, width, framebuffer_width),
        crop_bottom(y, height, framebuffer_height),
    )
}

fn crop_right(x: i32, width: u32, framebuffer_width: u32) -> u32 {
    framebuffer_width
        .saturating_sub(x.max(0) as u32)
        .saturating_sub(width)
}

fn crop_bottom(y: i32, height: u32, framebuffer_height: u32) -> u32 {
    framebuffer_height
        .saturating_sub(y.max(0) as u32)
        .saturating_sub(height)
}

pub fn mjpeg_command(
    source: &CaptureSource,
    request: &VirtualDisplayRequest,
) -> Result<Command, String> {
    let pipeline = mjpeg_pipeline(source, request)?;
    let mut command = Command::new("gst-launch-1.0");
    command.arg("-q").args(pipeline.split_whitespace());
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::{DisplayPosition, VirtualDisplayRequest};

    #[test]
    fn builds_h264_pipeline() {
        let request = VirtualDisplayRequest {
            width: 1920,
            height: 1080,
            refresh_rate: 60,
            position: DisplayPosition::Right,
        };
        let plan = plan_pipeline(
            &CaptureSource::PipeWireNode { node_id: 42 },
            &request,
            Codec::H264,
        );

        assert!(plan.pipeline.contains("pipewiresrc path=42"));
        assert!(plan.pipeline.contains("encoding-name=H264"));
        assert_eq!(plan.codec, Codec::H264);
    }

    #[test]
    fn builds_mjpeg_pipeline() {
        let request = VirtualDisplayRequest {
            width: 1920,
            height: 1080,
            refresh_rate: 60,
            position: DisplayPosition::Right,
        };
        let pipeline = mjpeg_pipeline(
            &CaptureSource::X11Rectangle {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
                framebuffer_width: 1920,
                framebuffer_height: 1080,
            },
            &request,
        )
        .expect("X11 rectangle should produce an MJPEG pipeline");

        assert!(pipeline.contains("ximagesrc"));
        assert!(pipeline.contains("videocrop left=0 top=0 right=0 bottom=0"));
        assert!(pipeline.contains("queue max-size-buffers=2"));
        assert!(pipeline.contains("videorate drop-only=true max-rate=24"));
        assert!(pipeline.contains("jpegenc idct-method=ifast quality=50"));
        assert!(pipeline.contains("multipartmux boundary=frame"));
        assert!(pipeline.contains("fdsink fd=1 sync=false async=false"));
        assert!(pipeline.contains("framerate=24/1"));
    }

    #[test]
    fn tunes_mjpeg_settings_by_resolution() {
        let fast = mjpeg_settings(&VirtualDisplayRequest {
            width: 1280,
            height: 720,
            refresh_rate: 60,
            position: DisplayPosition::Right,
        });
        assert_eq!(
            fast,
            MjpegSettings {
                frame_rate: 30,
                jpeg_quality: 55,
            }
        );

        let tablet = mjpeg_settings(&VirtualDisplayRequest {
            width: 2388,
            height: 1668,
            refresh_rate: 60,
            position: DisplayPosition::Right,
        });
        assert_eq!(
            tablet,
            MjpegSettings {
                frame_rate: 18,
                jpeg_quality: 42,
            }
        );

        let large_tablet = mjpeg_settings(&VirtualDisplayRequest {
            width: 2752,
            height: 2064,
            refresh_rate: 60,
            position: DisplayPosition::Right,
        });
        assert_eq!(
            large_tablet,
            MjpegSettings {
                frame_rate: 12,
                jpeg_quality: 38,
            }
        );
    }

    #[test]
    fn crops_x11_rectangle_from_framebuffer() {
        let request = VirtualDisplayRequest {
            width: 2388,
            height: 1668,
            refresh_rate: 60,
            position: DisplayPosition::Right,
        };
        let pipeline = mjpeg_pipeline(
            &CaptureSource::X11Rectangle {
                x: 6400,
                y: 0,
                width: 2388,
                height: 1668,
                framebuffer_width: 8788,
                framebuffer_height: 1668,
            },
            &request,
        )
        .expect("X11 rectangle should produce an MJPEG pipeline");

        assert!(pipeline.contains("videocrop left=6400 top=0 right=0 bottom=0"));
    }
}
