import { FrameRate, ResolutionPreset, VirtualDisplayRequest } from "./tauri";

export const resolutionPresets: Record<
  ResolutionPreset,
  { label: string; width: number; height: number }
> = {
  "720p": { label: "1280 x 720 (fast)", width: 1280, height: 720 },
  "1080p": { label: "1920 x 1080", width: 1920, height: 1080 },
  tablet_11: { label: "Tablet 11 in", width: 2388, height: 1668 },
  tablet_13: { label: "Tablet 13 in", width: 2752, height: 2064 },
};

export function buildResolutionRequest(
  preset: ResolutionPreset,
  frameRate: FrameRate,
): VirtualDisplayRequest {
  const resolution = resolutionPresets[preset];
  return {
    width: resolution.width,
    height: resolution.height,
    refresh_rate: frameRate,
    position: "right",
  };
}
