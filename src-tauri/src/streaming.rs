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
    let webrtc = gst_element_exists("webrtcbin").await;
    let h264 = gst_element_exists("x264enc").await || gst_element_exists("openh264enc").await;
    let vp8 = gst_element_exists("vp8enc").await;
    (webrtc, h264, vp8)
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
        } => {
            format!(
                "ximagesrc display-name=:0 startx={x} starty={y} endx={} endy={} use-damage=0",
                x + *width as i32,
                y + *height as i32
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
}
