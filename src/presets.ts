import { FrameRate, ResolutionPreset, VirtualDisplayRequest } from "./tauri";

export const resolutionPresets: Record<
  ResolutionPreset,
  { label: string; width: number; height: number }
> = {
  ipad_11: { label: "iPad 11 in", width: 2388, height: 1668 },
  ipad_13: { label: "iPad 13 in", width: 2752, height: 2064 },
  "1080p": { label: "1920 x 1080", width: 1920, height: 1080 },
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
