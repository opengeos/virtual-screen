import { invoke } from "@tauri-apps/api/core";

export type ResolutionPreset = "720p" | "1080p" | "ipad_11" | "ipad_13";
export type FrameRate = 15 | 30 | 60;

export interface VirtualDisplayRequest {
  width: number;
  height: number;
  refresh_rate: number;
  position: "right" | "left";
}

export interface SessionRequest {
  interface_name?: string | null;
  resolution: VirtualDisplayRequest;
  codec: "h264" | "vp8";
}

export interface SessionInfo {
  token: string;
  url: string;
  bind_addr: string;
  port: number;
  expires_at_epoch_ms: number;
  codec: string;
  bitrate_kbps: number;
}

export interface NetworkInterface {
  name: string;
  address: string;
  is_loopback: boolean;
}

export interface CompatibilityCheck {
  session_type: string;
  desktop: string;
  backend: string;
  can_create_virtual_display: boolean;
  capture_available: boolean;
  h264_available: boolean;
  vp8_available: boolean;
  missing_tools: string[];
  warnings: string[];
  fallback_guidance: string[];
}

export async function listNetworkInterfaces(): Promise<NetworkInterface[]> {
  return invoke("list_network_interfaces");
}

export async function runCompatibilityCheck(): Promise<CompatibilityCheck> {
  return invoke("run_compatibility_check");
}

export async function startSession(request: SessionRequest): Promise<SessionInfo> {
  return invoke("start_session", { request });
}

export async function stopSession(): Promise<void> {
  return invoke("stop_session");
}
